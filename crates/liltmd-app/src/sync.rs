//! Synchronized scrolling between the Source, Visual and Preview views.
//!
//! The shared anchor is a byte offset into the document (the topmost visible
//! block or line). When the user scrolls one view it reports its anchor; the
//! other views receive a pending target and scroll to the block containing
//! that offset on their next frame. Programmatic scrolls do not echo back, so
//! the views never fight each other.

use crate::doc::now_ms;
use liltmd_core::markdown::ParsedDoc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Source,
    Visual,
    Preview,
}

impl ViewKind {
    pub fn index(self) -> usize {
        match self {
            ViewKind::Source => 0,
            ViewKind::Visual => 1,
            ViewKind::Preview => 2,
        }
    }
}

/// A shared scroll position: a byte anchor plus how far through the block
/// containing that anchor the viewport top sits. Block-based views only know
/// block rectangles, so without the fraction a tall block would always map to
/// its own start and the views would drift apart inside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollAnchor {
    /// Block start byte for reported anchors, or the exact byte for an exact
    /// navigation target.
    pub byte: usize,
    /// Progress through the containing block, clamped to `0.0..=1.0`.
    pub fraction: f32,
}

impl ScrollAnchor {
    pub fn new(byte: usize, fraction: f32) -> Self {
        let fraction = if fraction.is_finite() {
            fraction.clamp(0.0, 1.0)
        } else {
            0.0
        };
        Self { byte, fraction }
    }

    pub fn at(byte: usize) -> Self {
        Self {
            byte,
            fraction: 0.0,
        }
    }
}

/// A pending scroll request. Navigation keeps its exact byte for the Source
/// view while block views scroll to the start of the containing block; scroll
/// reports carry the intra-block fraction so tall blocks stay aligned.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollTarget {
    pub anchor: ScrollAnchor,
    pub exact: bool,
}

/// Distance below the viewport top used as the "topmost visible" probe, and
/// the matching margin when positioning a programmatic scroll target.
pub const SCROLL_PROBE: f32 = 8.0;

const FOLLOW_FRACTION_TOLERANCE: f32 = 0.01;
const LAST_REPORT_FRACTION_TOLERANCE: f32 = 1e-6;
const LEGACY_BYTE_TOLERANCE: usize = 48;

#[derive(Debug, Clone)]
pub struct SyncState {
    pub selection: crate::selection::SelectionSync,
    /// Heading to resolve once a linked document has finished parsing.
    pub pending_fragment: Option<String>,
    pub enabled: bool,
    /// Current shared anchor (byte offset).
    pub anchor_byte: usize,
    /// The view that most recently drove the scroll.
    pub driver: Option<ViewKind>,
    pub driver_at_ms: u64,
    pending: [Option<ScrollTarget>; 3],
    /// Anchor a view is expected to land on after taking a pending request;
    /// its next report near that landing is treated as following.
    following: [Option<ScrollAnchor>; 3],
    /// Last reported anchor per view, used to suppress duplicate reports.
    last_reported: [Option<ScrollAnchor>; 3],
}

impl Default for SyncState {
    fn default() -> Self {
        Self {
            selection: Default::default(),
            pending_fragment: None,
            enabled: true,
            anchor_byte: 0,
            driver: None,
            driver_at_ms: 0,
            pending: [None; 3],
            following: [None; 3],
            last_reported: [None; 3],
        }
    }
}

impl SyncState {
    /// A view reports its current top anchor. If it differs from the last
    /// report for that view, the other views are queued to follow.
    pub fn report(&mut self, kind: ViewKind, top_byte: usize) {
        self.report_anchor(kind, ScrollAnchor::at(top_byte));
    }

    /// Report a scroll anchor with intra-block progress. Block views report
    /// `(block_start, fraction)`; Source reports the same normalized form so
    /// all three views compare anchors in the same coordinate space.
    pub fn report_anchor(&mut self, kind: ViewKind, anchor: ScrollAnchor) {
        if !self.enabled {
            return;
        }
        let anchor = ScrollAnchor::new(anchor.byte, anchor.fraction);
        let idx = kind.index();
        if let Some(last) = self.last_reported[idx] {
            if nearly_same(last, anchor) {
                return;
            }
        }
        // If the view is landing on a target it was told to scroll to, treat
        // it as following and don't echo the scroll back to the other views.
        if let Some(expected) = self.following[idx].take() {
            if follows_landing(expected, anchor) {
                self.last_reported[idx] = Some(anchor);
                return;
            }
        }
        self.last_reported[idx] = Some(anchor);
        self.anchor_byte = anchor.byte;
        self.driver = Some(kind);
        self.driver_at_ms = now_ms();
        let target = ScrollTarget {
            anchor,
            exact: false,
        };
        for other in [ViewKind::Source, ViewKind::Visual, ViewKind::Preview] {
            if other != kind {
                self.pending[other.index()] = Some(target);
            }
        }
    }

    /// Take the pending scroll target for a view (byte only; legacy helper).
    pub fn take_pending(&mut self, kind: ViewKind) -> Option<usize> {
        self.take_pending_target(kind)
            .map(|target| target.anchor.byte)
    }

    /// Look at a view's pending target without consuming it, so views can
    /// wait for a layout to exist before taking it.
    pub fn pending_target(&self, kind: ViewKind) -> Option<ScrollTarget> {
        self.pending[kind.index()]
    }

    /// Take the full pending target for a view.
    pub fn take_pending_target(&mut self, kind: ViewKind) -> Option<ScrollTarget> {
        let idx = kind.index();
        let target = self.pending[idx].take()?;
        self.following[idx] = Some(target.anchor);
        Some(target)
    }

    /// Refine the expected landing anchor for a view that has just applied a
    /// programmatic scroll, using its actual post-layout position.
    pub fn arm_following(&mut self, kind: ViewKind, expected: ScrollAnchor) {
        self.following[kind.index()] = Some(ScrollAnchor::new(expected.byte, expected.fraction));
    }

    /// Request that every view scroll to `byte` (outline navigation, search
    /// results, "go to definition" style actions). Source keeps exact-byte
    /// precision; block views scroll to the containing block's start.
    pub fn navigate_to(&mut self, byte: usize) {
        self.pending_fragment = None;
        self.anchor_byte = byte;
        let target = ScrollTarget {
            anchor: ScrollAnchor::at(byte),
            exact: true,
        };
        for view in [ViewKind::Source, ViewKind::Visual, ViewKind::Preview] {
            self.pending[view.index()] = Some(target);
        }
        self.following = [None; 3];
        self.last_reported = [None; 3];
    }

    /// Reset sync state (e.g. after switching documents).
    pub fn reset(&mut self, top_byte: usize) {
        self.selection = Default::default();
        self.pending_fragment = None;
        self.anchor_byte = top_byte;
        self.pending = [None; 3];
        self.following = [None; 3];
        self.last_reported = [None; 3];
        self.driver = None;
    }

    /// True if a view has a pending programmatic scroll.
    pub fn has_pending(&self, kind: ViewKind) -> bool {
        self.pending[kind.index()].is_some()
    }
}

fn nearly_same(a: ScrollAnchor, b: ScrollAnchor) -> bool {
    a.byte == b.byte && (a.fraction - b.fraction).abs() <= LAST_REPORT_FRACTION_TOLERANCE
}

fn follows_landing(expected: ScrollAnchor, actual: ScrollAnchor) -> bool {
    if expected.byte == actual.byte {
        (expected.fraction - actual.fraction).abs() <= FOLLOW_FRACTION_TOLERANCE
    } else {
        // Preserve the legacy tolerance for near-byte navigation landings.
        expected.byte.abs_diff(actual.byte) < LEGACY_BYTE_TOLERANCE
    }
}

/// Map a byte offset to the topmost block index whose range starts at or
/// before it (clamped to the last block). Used by block-based views.
pub fn block_index_for_byte(parsed: &ParsedDoc, byte: usize) -> Option<usize> {
    if parsed.blocks.is_empty() {
        return None;
    }
    let idx = parsed
        .blocks
        .partition_point(|b| b.range.start <= byte)
        .saturating_sub(1);
    Some(idx.min(parsed.blocks.len() - 1))
}

/// Resolve a block-based view's scroll offset for a pending target. Returns
/// `None` when no layout positions exist yet. Positions are `(block start
/// byte, top in content coordinates, height)`. The returned offset places the
/// target's intra-block fraction at the same probe distance used when
/// reporting, so block-to-block round trips do not drift.
pub fn resolve_block_target(
    positions: &[(usize, f32, f32)],
    target: ScrollTarget,
    probe_offset: f32,
) -> Option<f32> {
    if positions.is_empty() {
        return None;
    }
    let anchor = ScrollAnchor::new(target.anchor.byte, target.anchor.fraction);
    let idx = positions
        .partition_point(|(start, _, _)| *start <= anchor.byte)
        .saturating_sub(1)
        .min(positions.len() - 1);
    let (_, top, height) = positions[idx];
    let fraction = if target.exact { 0.0 } else { anchor.fraction };
    // The first block starts below the document margin, not at the scroll probe.
    if idx == 0 && fraction == 0.0 {
        return Some(0.0);
    }
    Some((top + fraction * height.max(0.0) - probe_offset).max(0.0))
}

/// Compute the anchor a block-based view should report (or expect to land on)
/// for a scroll offset and its last laid-out block positions.
pub fn anchor_for_scroll_offset(
    positions: &[(usize, f32, f32)],
    offset_y: f32,
    probe_offset: f32,
) -> Option<ScrollAnchor> {
    if positions.is_empty() {
        return None;
    }
    let probe = offset_y + probe_offset;
    let idx = positions
        .partition_point(|(_, top, _)| *top <= probe)
        .saturating_sub(1)
        .min(positions.len() - 1);
    let (start, top, height) = positions[idx];
    let fraction = if height > 0.0 {
        ((probe - top) / height).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some(ScrollAnchor::new(start, fraction))
}

/// Convert a byte offset into a normalized anchor: the containing block's
/// start byte plus progress through that block measured in lines and a
/// character-safe column fraction. This handles both tall multi-line blocks
/// and a single long wrapped paragraph where every visual line is one source
/// line.
pub fn anchor_for_byte(parsed: &ParsedDoc, text: &str, byte: usize) -> ScrollAnchor {
    let clamped = liltmd_core::text::clamp_offset(text, byte);
    if parsed.blocks.is_empty() {
        return ScrollAnchor::at(clamped);
    }
    if clamped < parsed.blocks[0].range.start {
        return ScrollAnchor::at(clamped);
    }
    let Some(idx) = block_index_for_byte(parsed, clamped) else {
        return ScrollAnchor::at(clamped);
    };
    let block = &parsed.blocks[idx];
    let block_start = block.range.start;
    if clamped <= block_start {
        return ScrollAnchor::new(block_start, 0.0);
    }

    let lines_ok = parsed.source_len == text.len()
        && !parsed.lines.is_empty()
        && block.lines.start < block.lines.end
        && block.lines.end <= parsed.lines.len();
    if lines_ok {
        let first = block.lines.start;
        let last_excl = block.lines.end.min(parsed.lines.len());
        let line_count = last_excl.saturating_sub(first).max(1);
        let global_line =
            liltmd_core::text::line_of_offset(&parsed.lines, clamped).clamp(first, last_excl - 1);
        let content = liltmd_core::text::line_content_range(text, &parsed.lines, global_line);
        let lo = content.start.min(text.len());
        let hi = content.end.min(text.len()).max(lo);
        let line_len = hi.saturating_sub(lo);
        let before = clamped.clamp(lo, hi).saturating_sub(lo);
        let intra = if line_len == 0 {
            0.0
        } else {
            (before as f32 / line_len as f32).clamp(0.0, 1.0)
        };
        let rel_line = (global_line - first) as f32;
        let fraction = ((rel_line + intra) / line_count as f32).clamp(0.0, 1.0);
        return ScrollAnchor::new(block_start, fraction);
    }

    let rel_start = liltmd_core::text::floor_char_boundary(text, block_start.min(text.len()));
    let rel_end = liltmd_core::text::floor_char_boundary(text, block.range.end.min(text.len()))
        .max(rel_start);
    let pos = clamped.clamp(rel_start, rel_end);
    anchor_for_byte_scan(block_start, rel_start, rel_end, pos, text)
}

fn anchor_for_byte_scan(
    block_start: usize,
    rel_start: usize,
    rel_end: usize,
    pos: usize,
    text: &str,
) -> ScrollAnchor {
    if pos <= rel_start || rel_end <= rel_start {
        return ScrollAnchor::new(block_start, 0.0);
    }
    let bytes = text.as_bytes();
    let mut newlines = 0usize;
    let mut line_start_rel = 0usize;
    for (i, &b) in bytes[rel_start..pos].iter().enumerate() {
        if b == b'\n' {
            newlines += 1;
            line_start_rel = i + 1;
        }
    }
    let line_index = newlines;
    let after = &bytes[pos..rel_end];
    let rest = after
        .iter()
        .position(|&b| b == b'\n')
        .unwrap_or(after.len());
    let before_in_line = pos.saturating_sub(rel_start + line_start_rel);
    let line_len = before_in_line + rest;
    let intra = if line_len == 0 {
        0.0
    } else {
        (before_in_line as f32 / line_len as f32).clamp(0.0, 1.0)
    };
    let total_newlines = bytes[rel_start..rel_end]
        .iter()
        .filter(|&&b| b == b'\n')
        .count();
    let line_count = total_newlines + 1;
    let fraction = ((line_index as f32 + intra) / line_count as f32).clamp(0.0, 1.0);
    ScrollAnchor::new(block_start, fraction)
}

/// Convert an anchor back to a UTF-8-safe byte offset in `text`. Fractional
/// anchors interpolate within the block's line/column span so Source can
/// scroll to the matching line, even within a long wrapped paragraph.
/// Exact anchors (fraction `0.0`) keep their byte.
pub fn byte_for_anchor(parsed: &ParsedDoc, text: &str, anchor: ScrollAnchor) -> usize {
    let anchor = ScrollAnchor::new(anchor.byte, anchor.fraction);
    let requested = liltmd_core::text::clamp_offset(text, anchor.byte);
    if anchor.fraction <= 0.0 {
        return requested;
    }
    let Some(idx) = block_index_for_byte(parsed, requested) else {
        return requested;
    };
    let block = &parsed.blocks[idx];
    let rel_start = liltmd_core::text::floor_char_boundary(text, block.range.start.min(text.len()));
    let rel_end = liltmd_core::text::floor_char_boundary(text, block.range.end.min(text.len()))
        .max(rel_start);

    let lines_ok = parsed.source_len == text.len()
        && !parsed.lines.is_empty()
        && block.lines.start < block.lines.end
        && block.lines.end <= parsed.lines.len();
    if lines_ok {
        let first = block.lines.start;
        let last_excl = block.lines.end.min(parsed.lines.len());
        let line_count = last_excl.saturating_sub(first).max(1);
        let scaled = anchor.fraction * line_count as f32;
        let rel_line = (scaled.floor() as usize).min(line_count - 1);
        let intra = (scaled - rel_line as f32).clamp(0.0, 1.0);
        let global_line = first + rel_line;
        let content = liltmd_core::text::line_content_range(text, &parsed.lines, global_line);
        let ls = liltmd_core::text::clamp_offset(text, content.start).clamp(rel_start, rel_end);
        let le = liltmd_core::text::clamp_offset(text, content.end).clamp(ls, rel_end);
        let len = le.saturating_sub(ls);
        let offset = if len == 0 {
            0
        } else {
            (len as f32 * intra).round() as usize
        };
        let target = ls.saturating_add(offset.min(len)).min(le);
        return liltmd_core::text::floor_char_boundary(text, target).clamp(ls, le);
    }

    byte_for_anchor_scan(block.range.start, rel_start, rel_end, text, anchor.fraction)
}

fn byte_for_anchor_scan(
    block_start: usize,
    rel_start: usize,
    rel_end: usize,
    text: &str,
    fraction: f32,
) -> usize {
    if rel_end <= rel_start {
        return liltmd_core::text::clamp_offset(text, block_start);
    }
    let bytes = &text.as_bytes()[rel_start..rel_end];
    let line_count = bytes.iter().filter(|&&b| b == b'\n').count() + 1;
    let scaled = fraction.clamp(0.0, 1.0) * line_count as f32;
    let target_line = (scaled.floor() as usize).min(line_count - 1);
    let intra = (scaled - target_line as f32).clamp(0.0, 1.0);
    let mut seen = 0usize;
    let mut line_start = 0usize;
    let mut line_end = bytes.len();
    if target_line == 0 {
        line_end = bytes
            .iter()
            .position(|&b| b == b'\n')
            .unwrap_or(bytes.len());
    } else {
        for (i, &b) in bytes.iter().enumerate() {
            if b == b'\n' {
                seen += 1;
                if seen == target_line {
                    line_start = i + 1;
                } else if seen == target_line + 1 {
                    line_end = i;
                    break;
                }
            }
        }
    }
    if line_end > line_start && bytes[line_end - 1] == b'\r' {
        line_end -= 1;
    }
    let line_len = line_end.saturating_sub(line_start);
    let intra_byte = if line_len == 0 {
        0
    } else {
        (line_len as f32 * intra).round() as usize
    };
    let target = rel_start + line_start + intra_byte.min(line_len);
    let target = target.min(rel_end).min(text.len());
    liltmd_core::text::floor_char_boundary(text, target).clamp(rel_start, rel_end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_queues_other_views() {
        let mut sync = SyncState::default();
        sync.report(ViewKind::Source, 120);
        assert_eq!(sync.anchor_byte, 120);
        assert_eq!(sync.take_pending(ViewKind::Visual), Some(120));
        assert_eq!(sync.take_pending(ViewKind::Preview), Some(120));
        assert_eq!(sync.take_pending(ViewKind::Source), None);
        // Duplicate reports are ignored.
        sync.report(ViewKind::Source, 120);
        assert_eq!(sync.take_pending(ViewKind::Visual), None);
    }

    #[test]
    fn following_views_do_not_echo_back() {
        let mut sync = SyncState::default();
        sync.report(ViewKind::Source, 200);
        let _ = sync.take_pending(ViewKind::Visual);
        // Visual lands near the target: treated as following, not driving.
        sync.report(ViewKind::Visual, 205);
        assert_eq!(sync.driver, Some(ViewKind::Source));
        assert_eq!(sync.take_pending(ViewKind::Source), None);
    }

    #[test]
    fn navigate_to_queues_all_views() {
        let mut sync = SyncState::default();
        sync.navigate_to(42);
        assert_eq!(sync.take_pending(ViewKind::Source), Some(42));
        assert_eq!(sync.take_pending(ViewKind::Visual), Some(42));
        assert_eq!(sync.take_pending(ViewKind::Preview), Some(42));
    }

    #[test]
    fn disabled_sync_ignores_reports() {
        let mut sync = SyncState {
            enabled: false,
            ..SyncState::default()
        };
        sync.report(ViewKind::Preview, 99);
        assert_eq!(sync.take_pending(ViewKind::Source), None);
    }

    use liltmd_core::markdown::BlockKind;

    fn tall_text() -> String {
        let mut s = String::from("# Tall block\n\n```rust\n");
        for i in 0..40 {
            s.push_str(&format!("let line_{i} = \"café 😀 {i}\";\n"));
        }
        s.push_str("```\n\nAfter the block.\n");
        s
    }

    fn block_positions(
        parsed: &ParsedDoc,
        tall_height: f32,
        short_height: f32,
    ) -> Vec<(usize, f32, f32)> {
        let mut y = 26.0f32;
        let mut out = Vec::new();
        for block in &parsed.blocks {
            let height = if matches!(block.kind, BlockKind::CodeBlock(_)) {
                tall_height
            } else {
                short_height
            };
            out.push((block.range.start, y, height));
            y += height + 14.0;
        }
        out
    }

    #[test]
    fn first_block_keeps_top_margin_without_losing_scroll_progress() {
        let positions = [(0, 26.0, 400.0), (100, 450.0, 30.0)];
        let mut sync = SyncState::default();
        sync.navigate_to(2);
        let target = sync.take_pending_target(ViewKind::Preview).unwrap();
        assert_eq!(
            resolve_block_target(&positions, target, SCROLL_PROBE),
            Some(0.0)
        );
        for offset in [0.0, 218.0, 442.0] {
            let anchor = anchor_for_scroll_offset(&positions, offset, SCROLL_PROBE).unwrap();
            let target = ScrollTarget {
                anchor,
                exact: false,
            };
            assert_eq!(
                resolve_block_target(&positions, target, SCROLL_PROBE),
                Some(offset)
            );
        }
    }

    #[test]
    fn block_fraction_maps_proportionally_across_different_heights() {
        let visual = vec![(0, 26.0, 60.0), (100, 100.0, 2400.0), (400, 2514.0, 50.0)];
        let preview = vec![(0, 26.0, 90.0), (100, 130.0, 4000.0), (400, 4144.0, 70.0)];
        for fraction in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            let anchor = ScrollAnchor::new(100, fraction);
            let target = ScrollTarget {
                anchor,
                exact: false,
            };
            let preview_y = resolve_block_target(&preview, target, SCROLL_PROBE).unwrap();
            let expected_y = (130.0 + fraction * 4000.0 - SCROLL_PROBE).max(0.0);
            assert!((preview_y - expected_y).abs() < 0.01);

            let landing = anchor_for_scroll_offset(&preview, preview_y, SCROLL_PROBE).unwrap();
            assert_eq!(landing.byte, 100);
            assert!((landing.fraction - fraction).abs() < 1e-4);

            // Mapping back to the visual layout lands on the same fraction.
            let visual_target = ScrollTarget {
                anchor: landing,
                exact: false,
            };
            let visual_y = resolve_block_target(&visual, visual_target, SCROLL_PROBE).unwrap();
            let back = anchor_for_scroll_offset(&visual, visual_y, SCROLL_PROBE).unwrap();
            assert_eq!(back.byte, 100);
            assert!((back.fraction - fraction).abs() < 1e-4);
        }
    }

    #[test]
    fn tall_block_report_and_follow_do_not_echo() {
        let mut sync = SyncState::default();
        let preview = vec![(0, 26.0, 90.0), (100, 130.0, 4000.0)];
        sync.report_anchor(ViewKind::Visual, ScrollAnchor::new(100, 0.5));
        let _ = sync.take_pending_target(ViewKind::Source);
        let target = sync.take_pending_target(ViewKind::Preview).unwrap();
        let y = resolve_block_target(&preview, target, SCROLL_PROBE).unwrap();
        let landing = anchor_for_scroll_offset(&preview, y, SCROLL_PROBE).unwrap();
        sync.arm_following(ViewKind::Preview, landing);
        sync.report_anchor(ViewKind::Preview, landing);
        assert_eq!(sync.driver, Some(ViewKind::Visual));
        assert!(sync.pending_target(ViewKind::Visual).is_none());
        assert!(sync.pending_target(ViewKind::Source).is_none());

        // A real manual scroll away from the landing drives again.
        sync.report_anchor(ViewKind::Preview, ScrollAnchor::new(100, 0.7));
        assert_eq!(sync.driver, Some(ViewKind::Preview));
        assert!(sync.pending_target(ViewKind::Visual).is_some());
    }

    #[test]
    fn navigation_landing_does_not_echo_back() {
        let mut sync = SyncState::default();
        sync.navigate_to(150);
        let _ = sync.take_pending_target(ViewKind::Visual);
        let _ = sync.take_pending_target(ViewKind::Source);
        let _ = sync.take_pending_target(ViewKind::Preview);
        // The block view lands on the containing block's start, not byte 150.
        let landing = ScrollAnchor::new(100, 0.0);
        sync.arm_following(ViewKind::Visual, landing);
        sync.report_anchor(ViewKind::Visual, landing);
        assert_eq!(sync.driver, None);
        assert_eq!(sync.anchor_byte, 150);
        assert!(sync.pending_target(ViewKind::Source).is_none());
        assert!(sync.pending_target(ViewKind::Preview).is_none());
    }

    #[test]
    fn anchor_for_byte_round_trips_inside_multibyte_tall_block() {
        let text = tall_text();
        let parsed = liltmd_core::parse_markdown(&text);
        let code = parsed
            .blocks
            .iter()
            .find(|b| matches!(b.kind, BlockKind::CodeBlock(_)))
            .unwrap();
        let block_start = code.range.start;

        for &line_start in &parsed.lines {
            if line_start < block_start || line_start >= code.range.end {
                continue;
            }
            let anchor = anchor_for_byte(&parsed, &text, line_start);
            assert_eq!(anchor.byte, block_start);
            assert!((0.0..=1.0).contains(&anchor.fraction));
            let back = byte_for_anchor(&parsed, &text, anchor);
            assert!(text.is_char_boundary(back));
            assert!((code.range.start..=code.range.end).contains(&back));
            let round = anchor_for_byte(&parsed, &text, back);
            assert_eq!(round.byte, block_start);
            assert!(
                (round.fraction - anchor.fraction).abs() < 0.001,
                "line start {line_start}: {} vs {}",
                round.fraction,
                anchor.fraction
            );
        }

        // Mid-line inside a multibyte character and non-boundary byte input
        // must clamp to a character boundary rather than panic.
        let mid = text[block_start..code.range.end]
            .find('é')
            .map(|i| block_start + i)
            .unwrap();
        let mid_anchor = anchor_for_byte(&parsed, &text, mid);
        assert_eq!(mid_anchor.byte, block_start);
        let mid_back = byte_for_anchor(&parsed, &text, mid_anchor);
        assert!(text.is_char_boundary(mid_back));
        let mid_round = anchor_for_byte(&parsed, &text, mid_back);
        assert_eq!(mid_round.byte, block_start);
        assert!((mid_round.fraction - mid_anchor.fraction).abs() < 0.01);

        let invalid = mid + 1; // inside the two-byte 'é'
        let clamped = anchor_for_byte(&parsed, &text, invalid);
        assert_eq!(clamped.byte, block_start);
        let clamped_back = byte_for_anchor(&parsed, &text, clamped);
        assert!(text.is_char_boundary(clamped_back));

        let past_end = anchor_for_byte(&parsed, &text, text.len() + 99);
        assert!((0.0..=1.0).contains(&past_end.fraction));
        assert!(text.is_char_boundary(byte_for_anchor(&parsed, &text, past_end)));
    }

    #[test]
    fn source_report_inside_tall_block_maps_to_block_views() {
        let text = tall_text();
        let parsed = liltmd_core::parse_markdown(&text);
        let code = parsed
            .blocks
            .iter()
            .find(|b| matches!(b.kind, BlockKind::CodeBlock(_)))
            .unwrap();
        let block_index = parsed
            .blocks
            .iter()
            .position(|b| b.range.start == code.range.start)
            .unwrap();
        let lines: Vec<usize> = parsed
            .lines
            .iter()
            .copied()
            .filter(|&l| (code.range.start + 1..code.range.end).contains(&l))
            .collect();
        let middle_line = lines[lines.len() / 2];
        let anchor = anchor_for_byte(&parsed, &text, middle_line);
        assert_eq!(anchor.byte, code.range.start);
        assert!((0.25..0.75).contains(&anchor.fraction));

        let mut sync = SyncState::default();
        sync.report_anchor(ViewKind::Source, anchor);
        let target = sync.pending_target(ViewKind::Preview).unwrap();
        assert!(!target.exact);
        assert_eq!(target.anchor.byte, code.range.start);
        assert!((target.anchor.fraction - anchor.fraction).abs() < 1e-6);

        let positions = block_positions(&parsed, 2000.0, 60.0);
        let (_, top, height) = positions[block_index];
        let y = resolve_block_target(&positions, target, SCROLL_PROBE).unwrap();
        let progress = (y + SCROLL_PROBE - top) / height;
        assert!((progress - anchor.fraction).abs() < 1e-4);
        assert!(y > top - SCROLL_PROBE);
        assert!(y < top + height);
    }

    #[test]
    fn navigation_keeps_exact_source_byte_and_block_start_views() {
        let text = tall_text();
        let parsed = liltmd_core::parse_markdown(&text);
        let code = parsed
            .blocks
            .iter()
            .find(|b| matches!(b.kind, BlockKind::CodeBlock(_)))
            .unwrap();
        let code_index = parsed
            .blocks
            .iter()
            .position(|b| b.range.start == code.range.start)
            .unwrap();
        let inside = parsed
            .lines
            .iter()
            .copied()
            .find(|&l| (code.range.start + 1..code.range.end).contains(&l))
            .unwrap();

        let mut sync = SyncState::default();
        sync.navigate_to(inside);
        let source_target = sync.pending_target(ViewKind::Source).unwrap();
        assert!(source_target.exact);
        assert_eq!(source_target.anchor.byte, inside);
        assert!(source_target.anchor.fraction.abs() < 1e-6);
        assert_eq!(
            byte_for_anchor(&parsed, &text, source_target.anchor),
            inside
        );

        let visual_target = sync.pending_target(ViewKind::Visual).unwrap();
        let positions = block_positions(&parsed, 2000.0, 60.0);
        let (block_start, top, _) = positions[code_index];
        let y = resolve_block_target(&positions, visual_target, SCROLL_PROBE).unwrap();
        assert!((y - (top - SCROLL_PROBE).max(0.0)).abs() < 0.01);
        let landing = anchor_for_scroll_offset(&positions, y, SCROLL_PROBE).unwrap();
        assert_eq!(landing.byte, block_start);
        assert!(landing.fraction.abs() < 1e-6);

        // A fractional target (from another view's report) interpolates into
        // the tall block instead of snapping to its start.
        let fractional = ScrollTarget {
            anchor: ScrollAnchor::new(code.range.start, 0.5),
            exact: false,
        };
        let mapped = byte_for_anchor(&parsed, &text, fractional.anchor);
        assert!(text.is_char_boundary(mapped));
        assert!(mapped > code.range.start);
        assert!(mapped < code.range.end);
        let round = anchor_for_byte(&parsed, &text, mapped);
        assert_eq!(round.byte, code.range.start);
        assert!((round.fraction - 0.5).abs() < 0.05);
    }
}
