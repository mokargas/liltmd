//! Markdown source editor: syntax-highlighted monospace editing with line
//! numbers, configurable wrapping and synchronized scrolling.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, text::CCursor, text::LayoutJob, Align, Color32, FontFamily, FontId, Pos2, Rect, Stroke,
    TextFormat, Ui, Vec2,
};
use liltmd_core::highlight::TokenKind;
use liltmd_core::markdown::{BlockKind, ParsedDoc};
use liltmd_core::text::line_of_offset;
use liltmd_core::Transaction;

use crate::doc::{OpenDoc, ParseService};
use crate::fonts;
use crate::rich::SearchHighlights;
use crate::sync::{SyncState, ViewKind};
use crate::theme::{Theme, TypographySettings};
use crate::workspace::Pane;

#[derive(Debug, Clone)]
pub struct RunStyle {
    pub family: FontFamily,
    pub size: f32,
    pub color: Color32,
    pub background: Color32,
    pub underline: Stroke,
    pub strikethrough: Stroke,
}

impl RunStyle {
    fn new(family: FontFamily, size: f32, color: Color32) -> Self {
        Self {
            family,
            size,
            color,
            background: Color32::TRANSPARENT,
            underline: Stroke::NONE,
            strikethrough: Stroke::NONE,
        }
    }
}

/// A non-overlapping styled run covering part of the source text.
#[derive(Clone)]
pub struct Run {
    pub range: Range<usize>,
    pub style: RunStyle,
}

/// Cached styling for one top-level block, with ranges relative to the block
/// start. Reused across edits as long as the block's text (and the theme /
/// source font size) is unchanged, so typing in one paragraph does not re-parse
/// inline markup or rebuild runs for the other thousands of blocks.
#[derive(Clone)]
pub struct StyleCacheEntry {
    pub text_hash: u64,
    pub style_key: u64,
    pub block_len: usize,
    pub runs: Vec<Run>,
}

pub type StyleCache = std::collections::HashMap<usize, StyleCacheEntry>;

/// Cached wrapped line heights for one top-level block.
#[derive(Clone)]
pub struct BlockHeightEntry {
    pub block_len: usize,
    pub style_key: u64,
    pub wrap_bits: u32,
    pub size_bits: u32,
    pub dark: bool,
    /// Non-zero for virtual-chunk height entries, keyed by mirror revision.
    pub chunk_rev: u64,
    pub line_heights: Vec<f32>,
}

pub type BlockHeightCache = std::collections::HashMap<(u64, usize), BlockHeightEntry>;

/// Apply `style` to `range`, splitting existing runs as needed.
fn set_range(runs: &mut Vec<Run>, range: Range<usize>, style: RunStyle) {
    let start = range.start;
    let end = range.end;
    if start >= end {
        return;
    }
    // Runs partition one contiguous block. Ordered tokens usually split just
    // the final run; never rebuild or re-sort the already styled prefix.
    let first = runs.partition_point(|r| r.range.end <= start);
    let last = runs.partition_point(|r| r.range.start < end);
    if first >= last {
        return;
    }
    let left = &runs[first];
    let right = &runs[last - 1];
    let before = (left.range.start < start).then(|| Run {
        range: left.range.start..start,
        style: left.style.clone(),
    });
    let after = (right.range.end > end).then(|| Run {
        range: end..right.range.end,
        style: right.style.clone(),
    });
    let middle = Run {
        range: start.max(left.range.start)..end.min(right.range.end),
        style,
    };
    runs.splice(
        first..last,
        [before, Some(middle), after].into_iter().flatten(),
    );
}

fn style_code(
    text: &str,
    cb: &liltmd_core::markdown::CodeBlock,
    cache: &mut crate::rich::CodeCache,
    runs: &mut Vec<Run>,
    theme: &Theme,
    size: f32,
    window: Range<usize>,
) {
    let base = cb.content.start;
    let code = crate::rich::source_code(cache, text, cb, window.end);
    let bytes = window.start.saturating_sub(base)..window.end.saturating_sub(base);
    for (range, kind) in code.spans(bytes) {
        let style = RunStyle::new(fonts::mono(), size, syntax_color(theme, kind));
        set_range(runs, base + range.start..base + range.end, style);
    }
}

fn syntax_color(theme: &Theme, kind: TokenKind) -> Color32 {
    theme.syntax.color(kind)
}

struct SourceStyles {
    base: RunStyle,
    marker: RunStyle,
    strong: RunStyle,
    emphasis: RunStyle,
    code: RunStyle,
    link: RunStyle,
    strike: RunStyle,
    math: RunStyle,
    heading: RunStyle,
    list_marker: RunStyle,
    muted: RunStyle,
    quote_marker: RunStyle,
    line_height: f32,
}

impl SourceStyles {
    fn new(theme: &Theme, typography: &TypographySettings) -> Self {
        let p = &theme.palette;
        let size = typography.source_font_size;
        let mono = fonts::mono();
        let line_height = size * 1.62;
        let base = RunStyle::new(mono.clone(), size, p.text_primary);
        let marker = RunStyle::new(mono, size, p.text_tertiary);
        let mut strong = base.clone();
        strong.family = fonts::family(fonts::MONO_BOLD);
        let mut emphasis = base.clone();
        emphasis.family = fonts::family(fonts::MONO_ITALIC);
        let mut code = base.clone();
        code.family = fonts::family(fonts::MONO_MEDIUM);
        code.color = syntax_color(theme, TokenKind::String);
        // No background tint: the whole editor is monospace already, and
        // per-glyph background meshes made large documents measurably slower
        // to lay out.
        let mut link = base.clone();
        link.color = p.accent_text;
        link.underline = Stroke::new(1.0, p.accent_text);
        let mut strike = base.clone();
        strike.color = p.text_secondary;
        strike.strikethrough = Stroke::new(1.0, p.text_secondary);
        let mut math = base.clone();
        math.color = syntax_color(theme, TokenKind::Function);
        let mut heading = base.clone();
        heading.family = fonts::family(fonts::MONO_SEMIBOLD);
        heading.color = p.text_primary;
        let mut list_marker = base.clone();
        list_marker.color = p.accent_text;
        let mut muted = base.clone();
        muted.color = p.text_tertiary;
        let mut quote_marker = base.clone();
        quote_marker.color = p.quote_bar;
        Self {
            base,
            marker,
            strong,
            emphasis,
            code,
            link,
            strike,
            math,
            heading,
            list_marker,
            muted,
            quote_marker,
            line_height,
        }
    }

    fn inline(&self) -> InlineStyles<'_> {
        InlineStyles {
            strong: &self.strong,
            emphasis: &self.emphasis,
            strike: &self.strike,
            code: &self.code,
            link: &self.link,
            math: &self.math,
            marker: &self.marker,
        }
    }
}

/// Fingerprint of everything the block styles depend on, besides the block
/// text itself.
fn source_style_key(theme: &Theme, size: f32) -> u64 {
    let p = &theme.palette;
    let mut buf = Vec::with_capacity(96);
    buf.push(theme.is_dark() as u8);
    buf.extend_from_slice(&size.to_bits().to_le_bytes());
    for c in [
        p.bg_app,
        p.bg_editor,
        p.bg_panel,
        p.text_primary,
        p.text_secondary,
        p.text_tertiary,
        p.accent,
        p.accent_text,
        p.code_bg,
        p.quote_bar,
        p.border_subtle,
        p.text_disabled,
    ] {
        buf.extend_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
    }
    for c in [
        theme.syntax.plain,
        theme.syntax.comment,
        theme.syntax.string,
        theme.syntax.keyword,
        theme.syntax.number,
        theme.syntax.function,
        theme.syntax.ty,
        theme.syntax.constant,
        theme.syntax.variable,
        theme.syntax.operator,
        theme.syntax.punctuation,
        theme.syntax.tag,
        theme.syntax.attribute,
        theme.syntax.heading,
    ] {
        buf.extend_from_slice(&[c.r(), c.g(), c.b()]);
    }
    liltmd_core::text::fnv1a64(&buf)
}

fn fnv_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

fn source_slice_hash(slice_start: usize, style_key: u64, text: &str) -> u64 {
    let hash = fnv_update(0xcbf2_9ce4_8422_2325, &(slice_start as u64).to_le_bytes());
    let hash = fnv_update(hash, &style_key.to_le_bytes());
    fnv_update(hash, text.as_bytes())
}

#[allow(clippy::too_many_arguments)]
fn block_style_entry<'a>(
    text: &str,
    block: &liltmd_core::markdown::Block,
    bi: usize,
    style_cache: &'a mut StyleCache,
    code_cache: &mut crate::rich::CodeCache,
    theme: &Theme,
    typography: &TypographySettings,
    styles: &SourceStyles,
    style_key: u64,
    block_count: usize,
) -> &'a StyleCacheEntry {
    let bstart = block.range.start.min(text.len());
    let bend = block.range.end.min(text.len()).max(bstart);
    let block_len = bend - bstart;
    let text_hash = liltmd_core::text::fnv1a64(&text.as_bytes()[bstart..bend]);
    let hit = style_cache.get(&bi).is_some_and(|entry| {
        entry.text_hash == text_hash && entry.style_key == style_key && entry.block_len == block_len
    });
    if !hit {
        let size = typography.source_font_size;
        let mono = fonts::mono();
        let mut runs = Vec::new();
        if bstart < bend {
            runs.push(Run {
                range: bstart..bend,
                style: styles.base.clone(),
            });
            match &block.kind {
                BlockKind::Heading {
                    marker,
                    content,
                    closing,
                    ..
                } => {
                    set_range(&mut runs, marker.clone(), styles.marker.clone());
                    set_range(&mut runs, content.clone(), styles.heading.clone());
                    if let Some(closing) = closing {
                        set_range(&mut runs, closing.clone(), styles.marker.clone());
                    }
                    style_inlines(text, content, &mut runs, &styles.inline());
                }
                BlockKind::Paragraph { content } => {
                    style_inlines(text, content, &mut runs, &styles.inline());
                }
                BlockKind::CodeBlock(cb) => {
                    if let Some(fence) = &cb.fence {
                        set_range(&mut runs, fence.clone(), styles.marker.clone());
                    }
                    style_code(
                        text,
                        cb,
                        code_cache,
                        &mut runs,
                        theme,
                        size,
                        cb.content.clone(),
                    );
                }
                BlockKind::MathBlock { content, fence } => {
                    set_range(&mut runs, fence.clone(), styles.marker.clone());
                    set_range(&mut runs, content.clone(), styles.math.clone());
                }
                BlockKind::FrontMatter(fm) => {
                    let first_line_end = text[fm.range.clone()]
                        .find('\n')
                        .map(|i| fm.range.start + i)
                        .unwrap_or(fm.range.end);
                    set_range(
                        &mut runs,
                        fm.range.start..first_line_end,
                        styles.marker.clone(),
                    );
                    let last_line_start = text[fm.range.clone()]
                        .rfind('\n')
                        .map(|i| fm.range.start + i + 1)
                        .unwrap_or(fm.range.start);
                    set_range(
                        &mut runs,
                        last_line_start..fm.range.end,
                        styles.marker.clone(),
                    );
                    for entry in &fm.entries {
                        set_range(
                            &mut runs,
                            entry.key_range.clone(),
                            styles.list_marker.clone(),
                        );
                        set_range(&mut runs, entry.value_range.clone(), styles.muted.clone());
                    }
                }
                BlockKind::Table(table) => {
                    set_range(&mut runs, table.delimiter.clone(), styles.marker.clone());
                    for row in std::iter::once(&table.header).chain(table.rows.iter()) {
                        style_table_row_pipes(text, &row.range, &mut runs, &styles.marker);
                        for cell in &row.cells {
                            style_inlines(text, &cell.content, &mut runs, &styles.inline());
                        }
                    }
                }
                BlockKind::BlockQuote { children } => {
                    style_quote_markers(text, &block.range, &mut runs, &styles.quote_marker);
                    for child in children {
                        style_nested_block(
                            text,
                            child,
                            &mut runs,
                            theme,
                            typography,
                            code_cache,
                            &styles.inline(),
                            &styles.list_marker,
                            &styles.heading,
                            &styles.muted,
                        );
                    }
                }
                BlockKind::List(list) => {
                    for item in &list.items {
                        set_range(&mut runs, item.marker.clone(), styles.list_marker.clone());
                        for child in &item.children {
                            style_nested_block(
                                text,
                                child,
                                &mut runs,
                                theme,
                                typography,
                                code_cache,
                                &styles.inline(),
                                &styles.list_marker,
                                &styles.heading,
                                &styles.muted,
                            );
                        }
                    }
                }
                BlockKind::FootnoteDef {
                    marker, children, ..
                } => {
                    set_range(&mut runs, marker.clone(), styles.list_marker.clone());
                    for child in children {
                        style_nested_block(
                            text,
                            child,
                            &mut runs,
                            theme,
                            typography,
                            code_cache,
                            &styles.inline(),
                            &styles.list_marker,
                            &styles.heading,
                            &styles.muted,
                        );
                    }
                }
                BlockKind::ThematicBreak => {
                    set_range(&mut runs, block.range.clone(), styles.muted.clone());
                }
                BlockKind::HtmlBlock { content } => {
                    set_range(
                        &mut runs,
                        content.clone(),
                        RunStyle::new(mono, size, syntax_color(theme, TokenKind::Comment)),
                    );
                }
                BlockKind::Unknown { raw } => {
                    let _ = raw;
                }
            }
        }
        // Store relative to the block start.
        let relative: Vec<Run> = runs
            .iter()
            .map(|r| Run {
                range: r.range.start.saturating_sub(bstart)..r.range.end.saturating_sub(bstart),
                style: r.style.clone(),
            })
            .collect();
        if style_cache.len() > block_count * 2 + 64 {
            style_cache.clear();
        }
        style_cache.insert(
            bi,
            StyleCacheEntry {
                text_hash,
                style_key,
                block_len,
                runs: relative,
            },
        );
    }
    style_cache.get(&bi).expect("block style cache entry")
}

fn append_styled_run(
    job: &mut LayoutJob,
    text: &str,
    range: Range<usize>,
    style: &RunStyle,
    line_height: f32,
) {
    let s = &text[range];
    if s.is_empty() {
        return;
    }
    job.append(
        s,
        0.0,
        TextFormat {
            font_id: FontId::new(style.size, style.family.clone()),
            color: style.color,
            background: style.background,
            underline: style.underline,
            strikethrough: style.strikethrough,
            line_height: Some(line_height),
            ..Default::default()
        },
    );
}

/// Project the last parse onto the live buffer. Only the replacement needs
/// plain styling; never index new UTF-8 text using old block offsets.
#[allow(clippy::too_many_arguments)]
fn live_source_job(
    text: &str,
    snapshot: &str,
    parsed: &ParsedDoc,
    theme: &Theme,
    typography: &TypographySettings,
    code_cache: &mut crate::rich::CodeCache,
    style_cache: &mut StyleCache,
    wrap_width: f32,
    range: Range<usize>,
) -> LayoutJob {
    let mut styled = |bytes| {
        build_markdown_job_range(
            snapshot,
            Some(parsed),
            theme,
            typography,
            code_cache,
            style_cache,
            wrap_width,
            bytes,
        )
    };
    let Some(edit) = Transaction::minimal_diff(snapshot, text) else {
        return styled(range);
    };
    let start = edit.start.clamp(range.start, range.end);
    let end = (edit.start + edit.text.len()).clamp(range.start, range.end);
    let mut job = if range.start < start {
        styled(range.start..start)
    } else {
        let mut job = LayoutJob::default();
        job.wrap.max_width = wrap_width;
        job
    };
    if start < end {
        let styles = SourceStyles::new(theme, typography);
        append_styled_run(&mut job, text, start..end, &styles.base, styles.line_height);
    }
    if end < range.end {
        let old_offset = |at| snapshot.len() - (text.len() - at);
        let tail = styled(old_offset(end)..old_offset(range.end));
        for section in tail.sections {
            let bytes = section.byte_range.start.0..section.byte_range.end.0;
            job.append(&tail.text[bytes], section.leading_space, section.format);
        }
    }
    job
}

/// Build a highlighted layout job for `range` bytes of the source text. The
/// returned job's text is exactly `&text[range]`, so the source editor can lay
/// out only the visible line window of a large document.
#[allow(clippy::too_many_arguments)]
pub fn build_markdown_job_range(
    text: &str,
    parsed: Option<&ParsedDoc>,
    theme: &Theme,
    typography: &TypographySettings,
    code_cache: &mut crate::rich::CodeCache,
    style_cache: &mut StyleCache,
    wrap_width: f32,
    range: Range<usize>,
) -> LayoutJob {
    let start = liltmd_core::text::floor_char_boundary(text, range.start.min(text.len()));
    let end = liltmd_core::text::ceil_char_boundary(text, range.end.min(text.len()));
    let start = start.min(end);
    let range = start..end;
    let styles = SourceStyles::new(theme, typography);
    let style_key = source_style_key(theme, typography.source_font_size);
    if style_cache
        .values()
        .next()
        .map(|e| e.style_key != style_key)
        .unwrap_or(false)
    {
        style_cache.clear();
    }

    // Styling is computed per top-level block (local run lists are small) and
    // cached per block index + block text hash, so an edit re-styles only the
    // block that changed while the layout job itself still covers the range.
    let mut all_runs: Vec<Run> = Vec::new();
    let mut cursor = range.start;
    if let Some(parsed) = parsed {
        let block_count = parsed.blocks.len();
        let first_block = parsed
            .blocks
            .partition_point(|b| b.range.start < range.start)
            .saturating_sub(1);
        for (bi, block) in parsed.blocks.iter().enumerate().skip(first_block) {
            let bstart = block.range.start.min(text.len());
            let bend = block.range.end.min(text.len()).max(bstart);
            if bend <= range.start {
                continue;
            }
            if bstart >= range.end {
                break;
            }
            if bstart > cursor {
                let gap_end = bstart.min(range.end);
                if cursor < gap_end {
                    all_runs.push(Run {
                        range: cursor..gap_end,
                        style: styles.base.clone(),
                    });
                }
                cursor = gap_end;
            }
            if bstart >= bend {
                cursor = cursor.max(bend).min(range.end);
                continue;
            }
            let clipped_start = bstart.max(range.start);
            let clipped_end = bend.min(range.end);
            let partial = clipped_start != bstart || clipped_end != bend;
            if partial
                && (bend - bstart > SOURCE_CHUNK_BYTES
                    || matches!(&block.kind, BlockKind::CodeBlock(_)))
            {
                let window = clipped_start..clipped_end;
                let mut runs = vec![Run {
                    range: window.clone(),
                    style: styles.base.clone(),
                }];
                style_block_window(
                    text, block, &window, &mut runs, theme, typography, code_cache, &styles,
                );
                all_runs.extend(runs);
                cursor = clipped_end;
                continue;
            }
            let entry = block_style_entry(
                text,
                block,
                bi,
                style_cache,
                code_cache,
                theme,
                typography,
                &styles,
                style_key,
                block_count,
            );
            for r in &entry.runs {
                let rs = (bstart + r.range.start).max(clipped_start).min(clipped_end);
                let re = (bstart + r.range.end).max(rs).min(clipped_end);
                if rs < re {
                    all_runs.push(Run {
                        range: rs..re,
                        style: r.style.clone(),
                    });
                }
            }
            cursor = cursor.max(bend).min(range.end);
        }
    }
    if cursor < range.end {
        all_runs.push(Run {
            range: cursor..range.end,
            style: styles.base.clone(),
        });
    }

    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    for run in all_runs {
        append_styled_run(&mut job, text, run.range, &run.style, styles.line_height);
    }
    job
}

/// Layout one top-level block in isolation to measure its wrapped line
/// heights. Used by the visible-window editor to maintain the document scroll
/// height without laying out the whole document on every edit.
#[allow(clippy::too_many_arguments)]
fn block_layout_job(
    text: &str,
    block: &liltmd_core::markdown::Block,
    bi: usize,
    theme: &Theme,
    typography: &TypographySettings,
    code_cache: &mut crate::rich::CodeCache,
    style_cache: &mut StyleCache,
    wrap_width: f32,
    styles: &SourceStyles,
    style_key: u64,
    block_count: usize,
) -> LayoutJob {
    let bstart = block.range.start.min(text.len());
    let bend = block.range.end.min(text.len()).max(bstart);
    let entry = block_style_entry(
        text,
        block,
        bi,
        style_cache,
        code_cache,
        theme,
        typography,
        styles,
        style_key,
        block_count,
    );
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    for r in &entry.runs {
        let rs = (bstart + r.range.start).min(bend);
        let re = (bstart + r.range.end).min(bend);
        if rs < re {
            append_styled_run(&mut job, text, rs..re, &r.style, styles.line_height);
        }
    }
    job
}

struct InlineStyles<'a> {
    strong: &'a RunStyle,
    emphasis: &'a RunStyle,
    strike: &'a RunStyle,
    code: &'a RunStyle,
    link: &'a RunStyle,
    math: &'a RunStyle,
    marker: &'a RunStyle,
}

fn style_inlines(text: &str, range: &Range<usize>, runs: &mut Vec<Run>, styles: &InlineStyles) {
    use liltmd_core::inline::InlineKind;
    let spans = liltmd_core::inline::parse_inlines(text, range);
    for span in spans {
        let r = &span.range;
        if r.end > text.len() || r.start >= r.end {
            continue;
        }
        let raw = &text[r.clone()];
        match &span.kind {
            InlineKind::Strong => {
                if raw.len() >= 4 {
                    set_range(runs, r.start..r.start + 2, styles.marker.clone());
                    set_range(runs, r.start + 2..r.end - 2, styles.strong.clone());
                    set_range(runs, r.end - 2..r.end, styles.marker.clone());
                }
            }
            InlineKind::Emphasis => {
                let m = if raw.starts_with('_') { 1 } else { 1 };
                if raw.len() > 2 * m {
                    set_range(runs, r.start..r.start + m, styles.marker.clone());
                    set_range(runs, r.start + m..r.end - m, styles.emphasis.clone());
                    set_range(runs, r.end - m..r.end, styles.marker.clone());
                }
            }
            InlineKind::Strikethrough => {
                if raw.len() >= 4 {
                    set_range(runs, r.start..r.start + 2, styles.marker.clone());
                    set_range(runs, r.start + 2..r.end - 2, styles.strike.clone());
                    set_range(runs, r.end - 2..r.end, styles.marker.clone());
                }
            }
            InlineKind::Code => {
                let ticks = raw
                    .chars()
                    .take_while(|c| *c == '`')
                    .count()
                    .min(raw.len() / 2);
                if ticks > 0 && r.end - r.start > 2 * ticks {
                    set_range(runs, r.start..r.start + ticks, styles.marker.clone());
                    set_range(runs, r.start + ticks..r.end - ticks, styles.code.clone());
                    set_range(runs, r.end - ticks..r.end, styles.marker.clone());
                }
            }
            InlineKind::Link { .. } => {
                if let Some(close_bracket) = raw.find("](") {
                    set_range(runs, r.start..r.start + 1, styles.marker.clone());
                    set_range(
                        runs,
                        r.start + 1..r.start + close_bracket,
                        styles.link.clone(),
                    );
                    set_range(runs, r.start + close_bracket..r.end, styles.marker.clone());
                } else {
                    set_range(runs, r.clone(), styles.link.clone());
                }
            }
            InlineKind::Image { .. } => {
                if let Some(close_bracket) = raw.find("](") {
                    set_range(runs, r.start..r.start + 2, styles.marker.clone());
                    set_range(
                        runs,
                        r.start + 2..r.start + close_bracket,
                        styles.link.clone(),
                    );
                    set_range(runs, r.start + close_bracket..r.end, styles.marker.clone());
                } else {
                    set_range(runs, r.clone(), styles.link.clone());
                }
            }
            InlineKind::InlineMath | InlineKind::DisplayMath => {
                set_range(runs, r.clone(), styles.math.clone());
            }
            InlineKind::FootnoteRef(_) => {
                set_range(runs, r.clone(), styles.link.clone());
            }
            InlineKind::Html => {
                set_range(runs, r.clone(), styles.marker.clone());
            }
            InlineKind::Text | InlineKind::SoftBreak | InlineKind::HardBreak => {}
        }
    }
}

fn style_table_row_pipes(text: &str, range: &Range<usize>, runs: &mut Vec<Run>, style: &RunStyle) {
    let raw = &text[range.clone()];
    let mut escaped = false;
    for (i, b) in raw.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
        } else if b == b'|' {
            set_range(runs, range.start + i..range.start + i + 1, style.clone());
        }
    }
}

fn style_quote_markers(text: &str, range: &Range<usize>, runs: &mut Vec<Run>, style: &RunStyle) {
    let mut pos = range.start;
    while pos < range.end {
        if let Some((s, e)) = liltmd_core::edit::quote_prefix_at(text, pos) {
            if e <= range.end {
                set_range(runs, s..e, style.clone());
            }
        }
        match text[pos..].find('\n') {
            Some(i) => pos += i + 1,
            None => break,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn style_nested_block(
    text: &str,
    block: &liltmd_core::markdown::Block,
    runs: &mut Vec<Run>,
    theme: &Theme,
    typography: &TypographySettings,
    code_cache: &mut crate::rich::CodeCache,
    styles: &InlineStyles,
    list_marker: &RunStyle,
    heading_style: &RunStyle,
    muted: &RunStyle,
) {
    let p = &theme.palette;
    let size = typography.source_font_size;
    let mono = fonts::mono();
    match &block.kind {
        BlockKind::Paragraph { content } => style_inlines(text, content, runs, styles),
        BlockKind::Heading {
            marker,
            content,
            closing,
            ..
        } => {
            set_range(runs, marker.clone(), muted.clone());
            set_range(runs, content.clone(), heading_style.clone());
            if let Some(c) = closing {
                set_range(runs, c.clone(), muted.clone());
            }
            style_inlines(text, content, runs, styles);
        }
        BlockKind::CodeBlock(cb) => {
            if let Some(fence) = &cb.fence {
                set_range(runs, fence.clone(), muted.clone());
            }
            style_code(text, cb, code_cache, runs, theme, size, cb.content.clone());
        }
        BlockKind::List(list) => {
            for item in &list.items {
                set_range(runs, item.marker.clone(), list_marker.clone());
                for child in &item.children {
                    style_nested_block(
                        text,
                        child,
                        runs,
                        theme,
                        typography,
                        code_cache,
                        styles,
                        list_marker,
                        heading_style,
                        muted,
                    );
                }
            }
        }
        BlockKind::BlockQuote { children } => {
            style_quote_markers(text, &block.range, runs, muted);
            for child in children {
                style_nested_block(
                    text,
                    child,
                    runs,
                    theme,
                    typography,
                    code_cache,
                    styles,
                    list_marker,
                    heading_style,
                    muted,
                );
            }
        }
        BlockKind::Table(table) => {
            set_range(runs, table.delimiter.clone(), muted.clone());
            for row in std::iter::once(&table.header).chain(table.rows.iter()) {
                style_table_row_pipes(text, &row.range, runs, muted);
                for cell in &row.cells {
                    style_inlines(text, &cell.content, runs, styles);
                }
            }
        }
        BlockKind::ThematicBreak => set_range(runs, block.range.clone(), muted.clone()),
        BlockKind::HtmlBlock { content } => {
            set_range(
                runs,
                content.clone(),
                RunStyle::new(mono.clone(), size, syntax_color(theme, TokenKind::Comment)),
            );
        }
        BlockKind::FootnoteDef {
            marker, children, ..
        } => {
            set_range(runs, marker.clone(), list_marker.clone());
            for child in children {
                style_nested_block(
                    text,
                    child,
                    runs,
                    theme,
                    typography,
                    code_cache,
                    styles,
                    list_marker,
                    heading_style,
                    muted,
                );
            }
        }
        BlockKind::MathBlock { content, fence } => {
            set_range(runs, fence.clone(), muted.clone());
            set_range(runs, content.clone(), styles.math.clone());
        }
        _ => {}
    }
    let _ = p;
}

fn clipped_range(range: &Range<usize>, window: &Range<usize>) -> Option<Range<usize>> {
    let start = range.start.max(window.start);
    let end = range.end.min(window.end);
    (start < end).then_some(start..end)
}

fn set_range_in_window(
    runs: &mut Vec<Run>,
    range: &Range<usize>,
    window: &Range<usize>,
    style: &RunStyle,
) {
    if let Some(range) = clipped_range(range, window) {
        set_range(runs, range, style.clone());
    }
}

fn style_inlines_in_window(
    text: &str,
    range: &Range<usize>,
    window: &Range<usize>,
    runs: &mut Vec<Run>,
    styles: &InlineStyles<'_>,
) {
    if let Some(range) = clipped_range(range, window) {
        style_inlines(text, &range, runs, styles);
    }
}

/// Style a bounded window of a large block without parsing or collecting runs
/// for the whole block. Markup crossing a chunk boundary is styled only for
/// the visible side, trading exact boundary styling for bounded work.
#[allow(clippy::too_many_arguments)]
fn style_block_window(
    text: &str,
    block: &liltmd_core::markdown::Block,
    window: &Range<usize>,
    runs: &mut Vec<Run>,
    theme: &Theme,
    typography: &TypographySettings,
    code_cache: &mut crate::rich::CodeCache,
    styles: &SourceStyles,
) {
    let size = typography.source_font_size;
    let inline = styles.inline();
    match &block.kind {
        BlockKind::Heading {
            marker,
            content,
            closing,
            ..
        } => {
            set_range_in_window(runs, marker, window, &styles.marker);
            set_range_in_window(runs, content, window, &styles.heading);
            if let Some(closing) = closing {
                set_range_in_window(runs, closing, window, &styles.marker);
            }
            style_inlines_in_window(text, content, window, runs, &inline);
        }
        BlockKind::Paragraph { content } => {
            style_inlines_in_window(text, content, window, runs, &inline);
        }
        BlockKind::CodeBlock(cb) => {
            if let Some(fence) = &cb.fence {
                set_range_in_window(runs, fence, window, &styles.marker);
            }
            style_code(text, cb, code_cache, runs, theme, size, window.clone());
        }
        BlockKind::MathBlock { content, fence } => {
            set_range_in_window(runs, fence, window, &styles.marker);
            set_range_in_window(runs, content, window, &styles.math);
        }
        BlockKind::FrontMatter(fm) => {
            let first_line_end = text[fm.range.clone()]
                .find('\n')
                .map(|i| fm.range.start + i)
                .unwrap_or(fm.range.end);
            set_range_in_window(
                runs,
                &(fm.range.start..first_line_end),
                window,
                &styles.marker,
            );
            let last_line_start = text[fm.range.clone()]
                .rfind('\n')
                .map(|i| fm.range.start + i + 1)
                .unwrap_or(fm.range.start);
            set_range_in_window(
                runs,
                &(last_line_start..fm.range.end),
                window,
                &styles.marker,
            );
            for entry in &fm.entries {
                set_range_in_window(runs, &entry.key_range, window, &styles.list_marker);
                set_range_in_window(runs, &entry.value_range, window, &styles.muted);
            }
        }
        BlockKind::Table(table) => {
            set_range_in_window(runs, &table.delimiter, window, &styles.marker);
            for row in std::iter::once(&table.header).chain(table.rows.iter()) {
                if let Some(range) = clipped_range(&row.range, window) {
                    style_table_row_pipes(text, &range, runs, &styles.marker);
                }
                for cell in &row.cells {
                    style_inlines_in_window(text, &cell.content, window, runs, &inline);
                }
            }
        }
        BlockKind::BlockQuote { children } => {
            if let Some(range) = clipped_range(&block.range, window) {
                style_quote_markers(text, &range, runs, &styles.quote_marker);
            }
            for child in children {
                if child.range.end > window.start && child.range.start < window.end {
                    style_block_window(
                        text, child, window, runs, theme, typography, code_cache, styles,
                    );
                }
            }
        }
        BlockKind::List(list) => {
            for item in &list.items {
                set_range_in_window(runs, &item.marker, window, &styles.list_marker);
                for child in &item.children {
                    if child.range.end > window.start && child.range.start < window.end {
                        style_block_window(
                            text, child, window, runs, theme, typography, code_cache, styles,
                        );
                    }
                }
            }
        }
        BlockKind::FootnoteDef {
            marker, children, ..
        } => {
            set_range_in_window(runs, marker, window, &styles.list_marker);
            for child in children {
                if child.range.end > window.start && child.range.start < window.end {
                    style_block_window(
                        text, child, window, runs, theme, typography, code_cache, styles,
                    );
                }
            }
        }
        BlockKind::ThematicBreak => {
            set_range_in_window(runs, &block.range, window, &styles.muted);
        }
        BlockKind::HtmlBlock { content } => {
            set_range_in_window(
                runs,
                content,
                window,
                &RunStyle::new(fonts::mono(), size, syntax_color(theme, TokenKind::Comment)),
            );
        }
        BlockKind::Unknown { raw } => {
            let _ = raw;
        }
    }
}

fn char_index_to_byte(s: &str, char_index: usize) -> usize {
    if char_index == 0 {
        return 0;
    }
    if s.is_ascii() {
        return char_index.min(s.len());
    }
    s.char_indices()
        .nth(char_index)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn byte_to_char_index(s: &str, byte: usize) -> usize {
    let byte = liltmd_core::text::floor_char_boundary(s, byte.min(s.len()));
    if s.is_ascii() {
        byte
    } else {
        s[..byte].chars().count()
    }
}

const WINDOWED_SOURCE_BYTES: usize = 96 * 1024;
const WINDOWED_SOURCE_LINES: usize = 1200;
const SOURCE_LINE_OVERSCAN: usize = 24;
/// Maximum bytes laid out in one virtual source chunk. Chunks are split on
/// UTF-8 boundaries (and never between CR and LF) regardless of newlines, so
/// a single very long logical line is still laid out in bounded pieces.
const SOURCE_CHUNK_BYTES: usize = 4 * 1024;
/// Vertical overscan in pixels for selecting the visible virtual chunk window.
const SOURCE_OVERSCAN_PX: f32 = 240.0;
/// Upper bound on bytes in one painted source window. Normal wrapped windows
/// stay well below this; it caps pathological wide/no-wrap virtual rows.
const SOURCE_WINDOW_MAX_BYTES: usize = 32 * 1024;
const SOURCE_CHUNK_CACHE_LIMIT: usize = 1024;

fn line_byte_range(line_starts: &[usize], line: usize, text_len: usize) -> Range<usize> {
    let start = line_starts
        .get(line)
        .copied()
        .unwrap_or(text_len)
        .min(text_len);
    let end = line_starts
        .get(line + 1)
        .copied()
        .unwrap_or(text_len)
        .min(text_len)
        .max(start);
    start..end
}

/// Split one logical line into virtual chunks of at most `SOURCE_CHUNK_BYTES`
/// bytes. Boundaries stay on UTF-8 character boundaries and never split CRLF;
/// when a boundary lands mid-line we prefer the last whitespace in the final
/// 64 bytes so words and markers stay intact where possible.
fn split_line_chunks(text: &str, start: usize, end: usize) -> Vec<Range<usize>> {
    let text_len = text.len();
    let start = start.min(text_len);
    let end = end.min(text_len).max(start);
    if end <= start {
        return Vec::new();
    }
    if end - start <= SOURCE_CHUNK_BYTES {
        return std::iter::once(start..end).collect();
    }
    let bytes = text.as_bytes();
    let mut chunks = Vec::with_capacity((end - start).div_ceil(SOURCE_CHUNK_BYTES) + 1);
    let mut pos = start;
    while pos < end {
        let mut next = pos.saturating_add(SOURCE_CHUNK_BYTES).min(end);
        if next < end {
            next = liltmd_core::text::floor_char_boundary(text, next);
            if next > pos + SOURCE_CHUNK_BYTES / 2 {
                let search_from = next.saturating_sub(64).max(pos + 1);
                if search_from < next
                    && text.is_char_boundary(search_from)
                    && text.is_char_boundary(next)
                {
                    if let Some(rel) = text[search_from..next].rfind([' ', '\t']) {
                        let candidate = search_from + rel + 1;
                        if candidate > pos && candidate <= next && text.is_char_boundary(candidate)
                        {
                            next = candidate;
                        }
                    }
                }
            }
            if next > pos && next < end && bytes[next - 1] == b'\r' && bytes[next] == b'\n' {
                next -= 1;
            }
            if next <= pos {
                next = liltmd_core::text::ceil_char_boundary(text, pos + 1).min(end);
            }
            if next <= pos {
                break;
            }
        }
        chunks.push(pos..next);
        pos = next;
    }
    chunks
}

#[allow(clippy::too_many_arguments)]
fn chunk_cache_get(
    cache: &BlockHeightCache,
    range: &Range<usize>,
    rev: u64,
    style_key: u64,
    wrap_bits: u32,
    size_bits: u32,
    dark: bool,
) -> Option<f32> {
    let key = (rev, range.start);
    let entry = cache.get(&key)?;
    if entry.chunk_rev == rev
        && entry.block_len == range.end.saturating_sub(range.start)
        && entry.style_key == style_key
        && entry.wrap_bits == wrap_bits
        && entry.size_bits == size_bits
        && entry.dark == dark
        && entry.line_heights.len() == 1
    {
        Some(entry.line_heights[0])
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn store_chunk_height(
    cache: &mut BlockHeightCache,
    range: &Range<usize>,
    rev: u64,
    style_key: u64,
    wrap_bits: u32,
    size_bits: u32,
    dark: bool,
    height: f32,
) {
    if cache.len() > SOURCE_CHUNK_CACHE_LIMIT {
        cache.retain(|_, entry| entry.chunk_rev == 0 || entry.chunk_rev == rev);
        if cache.len() > SOURCE_CHUNK_CACHE_LIMIT {
            cache.retain(|_, entry| entry.chunk_rev == 0);
        }
    }
    cache.insert(
        (rev, range.start),
        BlockHeightEntry {
            block_len: range.end.saturating_sub(range.start),
            style_key,
            wrap_bits,
            size_bits,
            dark,
            chunk_rev: rev,
            line_heights: vec![height],
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn cached_or_estimate_chunk_height(
    cache: &mut BlockHeightCache,
    text: &str,
    range: &Range<usize>,
    rev: u64,
    style_key: u64,
    wrap_bits: u32,
    size_bits: u32,
    dark: bool,
    row_h: f32,
    char_width: f32,
    wrap_width: f32,
    glyph_width: &mut dyn FnMut(char) -> f32,
) -> f32 {
    if let Some(height) = chunk_cache_get(cache, range, rev, style_key, wrap_bits, size_bits, dark)
    {
        return height;
    }
    let height = estimate_line_height(
        &text[range.clone()],
        row_h,
        char_width,
        wrap_width,
        glyph_width,
    );
    let height = if height.is_finite() && height > 0.0 {
        height
    } else {
        row_h.max(1.0)
    };
    store_chunk_height(
        cache, range, rev, style_key, wrap_bits, size_bits, dark, height,
    );
    height
}

fn use_windowed_source(doc: &OpenDoc) -> bool {
    doc.source.mirror.len() > WINDOWED_SOURCE_BYTES || doc.source.line_count > WINDOWED_SOURCE_LINES
}

fn base_cell_metrics(ui: &Ui, styles: &SourceStyles) -> (f32, f32) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    append_styled_run(&mut job, "x", 0..1, &styles.base, styles.line_height);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let (row_height, char_width) = galley
        .rows
        .first()
        .map(|row| (row.size.y, row.size.x))
        .unwrap_or((styles.line_height, styles.base.size * 0.6));
    let row_height = if row_height > 0.0 {
        row_height
    } else {
        styles.line_height
    };
    let char_width = if char_width > 0.0 {
        char_width
    } else {
        styles.base.size * 0.6
    };
    (row_height, char_width)
}

fn estimate_line_height(
    segment: &str,
    row_height: f32,
    char_width: f32,
    wrap_width: f32,
    mut glyph_width: impl FnMut(char) -> f32,
) -> f32 {
    if !wrap_width.is_finite() || wrap_width <= 0.0 || row_height <= 0.0 {
        return row_height;
    }
    let segment = segment.trim_end_matches(['\r', '\n']);
    let width = if segment.is_ascii() && !segment.contains('\t') {
        segment.len() as f32 * char_width
    } else {
        segment
            .chars()
            .map(|c| {
                if c.is_ascii() && c != '\t' {
                    char_width
                } else {
                    glyph_width(c)
                }
            })
            .sum()
    };
    row_height * (width / wrap_width).ceil().max(1.0)
}

fn line_heights_from_galley(
    galley: &egui::Galley,
    expected_lines: usize,
    fallback: f32,
) -> Vec<f32> {
    let mut out = Vec::with_capacity(expected_lines);
    let mut acc = 0.0f32;
    for row in &galley.rows {
        acc += row.size.y.max(1.0);
        if row.ends_with_newline {
            out.push(acc);
            acc = 0.0;
        }
    }
    if out.len() < expected_lines {
        out.push(acc.max(fallback));
    }
    while out.len() < expected_lines {
        out.push(fallback);
    }
    out.truncate(expected_lines);
    for h in &mut out {
        if *h <= 0.0 {
            *h = fallback;
        }
    }
    if out.is_empty() {
        out.push(fallback);
    }
    out
}

/// Ensure the per-line height table (`line_heights`/`line_tops`) matches the
/// current mirror text, parse, theme and wrap width. Small documents are
/// measured exactly from cached block layouts; large documents start from
/// cheap line estimates and measure only the visible window.
fn ensure_line_metrics(
    ui: &Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    wrap_width: f32,
) {
    let parsed_key = doc.parsed_rev;
    let style_key = source_style_key(theme, typography.source_font_size);
    let wrap_bits = wrap_width.to_bits();
    let size_bits = typography.source_font_size.to_bits();
    let dark = theme.is_dark();
    let rev = doc.source.mirror_rev;
    let expected_tops = doc.source.line_starts.len() + 1;
    if doc.source.heights_parsed_rev == parsed_key
        && doc.source.heights_wrap_bits == wrap_bits
        && doc.source.heights_size_bits == size_bits
        && doc.source.heights_dark == dark
        && doc.source.heights_style_key == style_key
        && doc.source.line_tops.len() == expected_tops
        && doc.source.line_heights.len() + 1 == expected_tops
    {
        // While a parse is pending, the painted window corrects edited rows.
        // A new parse or a changed line count rebuilds the offscreen estimates.
        doc.source.heights_rev = rev;
        return;
    }

    let styles = SourceStyles::new(theme, typography);
    let (row_h, char_width) = base_cell_metrics(ui, &styles);
    doc.source.row_height = row_h;
    if use_windowed_source(doc) {
        let source = &mut doc.source;
        source.block_heights.retain(|_, entry| entry.chunk_rev == 0);
        let font = FontId::new(styles.base.size, styles.base.family.clone());
        let mut heights = Vec::with_capacity(source.line_starts.len());
        ui.fonts_mut(|fonts| {
            let mut widths = std::collections::HashMap::new();
            let mut glyph_width = |c: char| {
                *widths
                    .entry(c)
                    .or_insert_with(|| fonts.glyph_width(&font, c))
            };
            for (line, &start) in source.line_starts.iter().enumerate() {
                let end = source
                    .line_starts
                    .get(line + 1)
                    .copied()
                    .unwrap_or(source.mirror.len())
                    .min(source.mirror.len())
                    .max(start.min(source.mirror.len()));
                let start = start.min(source.mirror.len());
                if wrap_width.is_finite() && end.saturating_sub(start) > SOURCE_CHUNK_BYTES {
                    let mut height = 0.0f32;
                    for range in split_line_chunks(&source.mirror, start, end) {
                        height += estimate_line_height(
                            &source.mirror[range],
                            row_h,
                            char_width,
                            wrap_width,
                            &mut glyph_width,
                        );
                    }
                    heights.push(height);
                } else {
                    heights.push(estimate_line_height(
                        &source.mirror[start..end],
                        row_h,
                        char_width,
                        wrap_width,
                        &mut glyph_width,
                    ));
                }
            }
        });
        let mut tops = Vec::with_capacity(heights.len() + 1);
        tops.push(0.0);
        let mut total = 0.0f32;
        for h in &heights {
            total += *h;
            tops.push(total);
        }
        source.line_heights = heights;
        source.line_tops = tops;
        source.heights_rev = rev;
        source.heights_parsed_rev = parsed_key;
        source.heights_wrap_bits = wrap_bits;
        source.heights_size_bits = size_bits;
        source.heights_dark = dark;
        source.heights_style_key = style_key;
        return;
    }

    let mirror = &doc.parsed_text;
    let parsed = &doc.parsed;
    let source = &mut doc.source;
    let line_count = parsed.lines.len().max(1);
    let mut heights = vec![row_h; line_count];
    for (bi, block) in parsed.blocks.iter().enumerate() {
        let bstart = block.range.start.min(mirror.len());
        let bend = block.range.end.min(mirror.len()).max(bstart);
        if bstart >= bend {
            continue;
        }
        let start_line = parsed
            .lines
            .partition_point(|&s| s <= bstart)
            .saturating_sub(1)
            .min(line_count - 1);
        let expected_lines = mirror[bstart..bend].split('\n').count().max(1);
        let block_len = bend - bstart;
        let content_hash = liltmd_core::text::fnv1a64(&mirror.as_bytes()[bstart..bend]);
        let key = (content_hash, block_len);
        let cached = source
            .block_heights
            .get(&key)
            .filter(|e| {
                e.chunk_rev == 0
                    && e.block_len == block_len
                    && e.style_key == style_key
                    && e.wrap_bits == wrap_bits
                    && e.size_bits == size_bits
                    && e.dark == dark
                    && e.line_heights.len() == expected_lines
            })
            .map(|e| e.line_heights.clone());
        let line_heights = match cached {
            Some(v) => v,
            None => {
                let job = block_layout_job(
                    mirror,
                    block,
                    bi,
                    theme,
                    typography,
                    &mut source.code_cache,
                    &mut source.style_cache,
                    wrap_width,
                    &styles,
                    style_key,
                    parsed.blocks.len(),
                );
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                let v = line_heights_from_galley(&galley, expected_lines, row_h);
                if source.block_heights.len() > parsed.blocks.len() * 2 + 64 {
                    source.block_heights.clear();
                }
                source.block_heights.insert(
                    key,
                    BlockHeightEntry {
                        block_len,
                        style_key,
                        wrap_bits,
                        size_bits,
                        dark,
                        chunk_rev: 0,
                        line_heights: v.clone(),
                    },
                );
                v
            }
        };
        for (offset, h) in line_heights.iter().enumerate() {
            let line = start_line + offset;
            if line < heights.len() {
                heights[line] = *h;
            }
        }
    }
    // A newline edit shifts the following rows. Splice at the edit, not EOF.
    if line_count != source.line_starts.len() {
        if let Some(edit) = Transaction::minimal_diff(mirror, &source.mirror) {
            let first = line_of_offset(&parsed.lines, edit.start);
            let last = line_of_offset(&parsed.lines, edit.end);
            let count = edit.text.matches('\n').count() + 1;
            heights.splice(first..=last, std::iter::repeat_n(row_h, count));
        }
    }
    let mut tops = Vec::with_capacity(heights.len() + 1);
    tops.push(0.0);
    let mut total = 0.0f32;
    for h in &heights {
        total += *h;
        tops.push(total);
    }
    source.line_heights = heights;
    source.line_tops = tops;
    source.heights_rev = rev;
    source.heights_parsed_rev = parsed_key;
    source.heights_wrap_bits = wrap_bits;
    source.heights_size_bits = size_bits;
    source.heights_dark = dark;
    source.heights_style_key = style_key;
}

fn apply_line_updates(doc: &mut OpenDoc, updates: &[(usize, f32)], fallback: f32) {
    if updates.is_empty() {
        return;
    }
    let source = &mut doc.source;
    let heights_len = source.line_heights.len();
    if source.line_tops.len() != heights_len + 1 || heights_len == 0 {
        return;
    }
    let mut first_changed = None;
    for &(line, h) in updates {
        if line >= heights_len {
            continue;
        }
        let h = if h.is_finite() && h > 0.0 {
            h
        } else {
            fallback
        };
        if (source.line_heights[line] - h).abs() > 0.01 {
            source.line_heights[line] = h;
            first_changed = Some(first_changed.map_or(line, |first: usize| first.min(line)));
        }
    }
    let Some(first_changed) = first_changed else {
        return;
    };
    let mut total = source.line_tops[first_changed];
    for idx in first_changed..heights_len {
        total += source.line_heights[idx];
        source.line_tops[idx + 1] = total;
    }
}

fn update_line_heights(doc: &mut OpenDoc, first_line: usize, measured: &[f32], fallback: f32) {
    if measured.is_empty() {
        return;
    }
    let heights_len = doc.source.line_heights.len();
    let start = first_line.min(heights_len);
    let end = start.saturating_add(measured.len()).min(heights_len);
    let updates: Vec<(usize, f32)> = (start..end)
        .map(|line| (line, measured[line - start]))
        .collect();
    apply_line_updates(doc, &updates, fallback);
}

/// Measure exact wrapped line heights for a bounded logical-line window and
/// recompute only the affected suffix of `line_tops`. Long logical lines are
/// measured in bounded virtual chunks instead of laying out the whole line.
#[allow(clippy::too_many_arguments)]
fn measure_line_window(
    ui: &Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    wrap_width: f32,
    first_line: usize,
    last_line: usize,
    row_h: f32,
) {
    let line_count = doc.source.line_starts.len();
    if line_count == 0 || doc.source.line_heights.is_empty() {
        return;
    }
    let first_line = first_line.min(line_count - 1);
    let last_line = last_line.min(line_count - 1).max(first_line);
    let styles = SourceStyles::new(theme, typography);
    let (_, char_width) = base_cell_metrics(ui, &styles);
    let font = FontId::new(styles.base.size, styles.base.family.clone());
    let style_key = source_style_key(theme, typography.source_font_size);
    let wrap_bits = wrap_width.to_bits();
    let size_bits = typography.source_font_size.to_bits();
    let dark = theme.is_dark();
    let rev = doc.source.mirror_rev;
    let mut line = first_line;
    while line <= last_line {
        let mirror_len = doc.source.mirror.len();
        let line_range = line_byte_range(&doc.source.line_starts, line, mirror_len);
        if line_range.end.saturating_sub(line_range.start) > SOURCE_CHUNK_BYTES
            && !wrap_width.is_finite()
        {
            let prefix_end = line_range
                .start
                .saturating_add(SOURCE_CHUNK_BYTES)
                .min(line_range.end);
            let prefix_end = liltmd_core::text::floor_char_boundary(
                &doc.source.mirror,
                prefix_end.max(line_range.start),
            );
            let measured = if prefix_end > line_range.start {
                let job = live_source_job(
                    &doc.source.mirror,
                    &doc.parsed_text,
                    &doc.parsed,
                    theme,
                    typography,
                    &mut doc.source.code_cache,
                    &mut doc.source.style_cache,
                    wrap_width,
                    line_range.start..prefix_end,
                );
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                line_heights_from_galley(&galley, 1, row_h)
            } else {
                vec![row_h]
            };
            apply_line_updates(doc, &[(line, measured[0])], row_h);
            line += 1;
            continue;
        }
        if line_range.end.saturating_sub(line_range.start) > SOURCE_CHUNK_BYTES {
            let chunks = build_chunks_for_lines(
                ui,
                &font,
                &doc.source.mirror,
                &doc.source.line_starts,
                &doc.source.line_tops,
                &doc.source.line_heights,
                line,
                line,
                rev,
                style_key,
                wrap_bits,
                size_bits,
                dark,
                row_h,
                char_width,
                wrap_width,
                &mut doc.source.block_heights,
            );
            if let Some(first) = chunks.first() {
                let job = live_source_job(
                    &doc.source.mirror,
                    &doc.parsed_text,
                    &doc.parsed,
                    theme,
                    typography,
                    &mut doc.source.code_cache,
                    &mut doc.source.style_cache,
                    wrap_width,
                    first.range.clone(),
                );
                let galley = ui.fonts_mut(|f| f.layout_job(job));
                let measured = line_heights_from_galley(&galley, 1, row_h);
                let height = measured[0];
                store_chunk_height(
                    &mut doc.source.block_heights,
                    &first.range,
                    rev,
                    style_key,
                    wrap_bits,
                    size_bits,
                    dark,
                    height,
                );
                let total: f32 = chunks
                    .iter()
                    .enumerate()
                    .map(|(idx, chunk)| if idx == 0 { height } else { chunk.height })
                    .sum();
                apply_line_updates(doc, &[(line, total)], row_h);
            }
            line += 1;
            continue;
        }
        let group_first = line;
        let slice_start = line_range.start;
        let mut group_last = line;
        let mut slice_end = line_range.end;
        while group_last < last_line {
            let next = group_last + 1;
            let next_range = line_byte_range(&doc.source.line_starts, next, mirror_len);
            if next_range.end.saturating_sub(slice_start) > SOURCE_CHUNK_BYTES {
                break;
            }
            group_last = next;
            slice_end = next_range.end;
        }
        let expected_lines = group_last - group_first + 1;
        let measured = if slice_end > slice_start {
            let job = live_source_job(
                &doc.source.mirror,
                &doc.parsed_text,
                &doc.parsed,
                theme,
                typography,
                &mut doc.source.code_cache,
                &mut doc.source.style_cache,
                wrap_width,
                slice_start..slice_end,
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            line_heights_from_galley(&galley, expected_lines, row_h)
        } else {
            vec![row_h; expected_lines]
        };
        update_line_heights(doc, group_first, &measured, row_h);
        line = group_last + 1;
    }
}

fn line_at_y(tops: &[f32], y: f32) -> usize {
    let lines = tops.len().saturating_sub(1);
    if lines == 0 {
        return 0;
    }
    if y <= 0.0 {
        return 0;
    }
    if y >= tops[lines] {
        return lines - 1;
    }
    tops.partition_point(|&t| t <= y)
        .saturating_sub(1)
        .min(lines - 1)
}

fn window_line_range(tops: &[f32], top_y: f32, bottom_y: f32, overscan: usize) -> (usize, usize) {
    let lines = tops.len().saturating_sub(1);
    if lines == 0 {
        return (0, 0);
    }
    let first = line_at_y(tops, top_y.max(0.0));
    let last = line_at_y(tops, bottom_y.max(0.0)).min(lines - 1);
    (
        first.saturating_sub(overscan),
        (last + overscan).min(lines - 1),
    )
}

fn edit_labels(
    inserted: &str,
    replaced_chars: usize,
    at_empty_range: bool,
) -> (&'static str, Option<&'static str>) {
    let inserted_chars = inserted.chars().count();
    if at_empty_range && inserted_chars == 1 && !inserted.contains('\n') {
        ("Typing", Some("typing"))
    } else if inserted.is_empty() && replaced_chars == 1 {
        ("Delete", Some("backspace"))
    } else if inserted.is_empty() && replaced_chars > 0 {
        ("Delete", None)
    } else if inserted_chars > 1 && replaced_chars == 0 {
        ("Insert", None)
    } else {
        ("Edit", None)
    }
}

fn apply_source_replacement(
    doc: &mut OpenDoc,
    parse_service: &ParseService,
    range: Range<usize>,
    replacement: &str,
    label: &'static str,
    merge_key: Option<&'static str>,
) -> bool {
    let text_len = doc.source.mirror.len();
    let start =
        liltmd_core::text::floor_char_boundary(&doc.source.mirror, range.start.min(text_len));
    let end = liltmd_core::text::ceil_char_boundary(&doc.source.mirror, range.end.min(text_len));
    let start = start.min(end);
    if start == end && replacement.is_empty() {
        return false;
    }
    let old_rev = doc.doc.revision();
    let mirror_aligned = doc.source.mirror_rev == old_rev;
    let mut tx = Transaction::new(label).edit(liltmd_core::TextEdit {
        start,
        end,
        text: replacement.to_string(),
    });
    if let Some(key) = merge_key {
        tx = tx.merge_key(key);
    }
    match doc.doc.apply(tx) {
        Ok(_) => {
            if mirror_aligned
                && end <= doc.source.mirror.len()
                && doc.source.mirror.is_char_boundary(start)
                && doc.source.mirror.is_char_boundary(end)
            {
                doc.source.mirror.replace_range(start..end, replacement);
            } else {
                let mut text = String::new();
                doc.doc.write_to(&mut text);
                doc.source.mirror = text;
            }
            doc.source.mirror_rev = doc.doc.revision();
            doc.refresh_parse(parse_service);
            doc.refresh_source_line_index();
            let blocks_len = doc.parsed.blocks.len();
            crate::rich::trim_code_cache(&mut doc.source.code_cache, blocks_len);
            doc.source.heights_rev = u64::MAX;
            doc.source.galley_cache = None;
            doc.source.last_galley = None;
            doc.source.galley_rev = u64::MAX;
            true
        }
        Err(err) => {
            log::warn!("source edit rejected: {err}");
            false
        }
    }
}

fn word_range_at(text: &str, byte: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let mut start = clamp_to_char(text, byte);
    if start == text.len() {
        start = prev_char_boundary(text, start);
    }
    let ch = text[start..].chars().next().unwrap_or(' ');
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let word = is_word(ch);
    let mut s = start;
    while s > 0 {
        let p = prev_char_boundary(text, s);
        let c = text[p..s].chars().next().unwrap_or(' ');
        if is_word(c) == word {
            s = p;
        } else {
            break;
        }
    }
    let mut e = start + ch.len_utf8();
    while e < text.len() {
        let c = text[e..].chars().next().unwrap_or(' ');
        if is_word(c) == word {
            e += c.len_utf8();
        } else {
            break;
        }
    }
    s..e
}

fn selection_anchor(cursor: usize, selection: Option<(usize, usize)>) -> Option<usize> {
    let (s, e) = selection?;
    if s == e {
        None
    } else if cursor <= s {
        Some(e)
    } else if cursor >= e {
        Some(s)
    } else {
        Some(cursor)
    }
}

fn clamp_to_char(text: &str, byte: usize) -> usize {
    liltmd_core::text::floor_char_boundary(text, byte.min(text.len()))
}

fn next_char_boundary(text: &str, byte: usize) -> usize {
    let byte = clamp_to_char(text, byte);
    text[byte..]
        .chars()
        .next()
        .map(|c| byte + c.len_utf8())
        .unwrap_or(byte)
}

fn prev_char_boundary(text: &str, byte: usize) -> usize {
    let byte = clamp_to_char(text, byte);
    text[..byte]
        .chars()
        .next_back()
        .map(|c| byte - c.len_utf8())
        .unwrap_or(byte)
}

fn line_content_end(text: &str, line_start: usize) -> usize {
    let rest = &text[line_start..];
    let end = rest
        .find('\n')
        .map(|i| line_start + i)
        .unwrap_or(text.len());
    if end > line_start && text.as_bytes()[end - 1] == b'\r' {
        end - 1
    } else {
        end
    }
}

fn vertical_target(doc: &OpenDoc, cursor: usize, delta: isize) -> usize {
    let text = &doc.source.mirror;
    let starts = &doc.source.line_starts;
    let lines = starts.len().max(1);
    let line = line_of_offset(starts, clamp_to_char(text, cursor)).min(lines - 1);
    let line_start = starts.get(line).copied().unwrap_or(0);
    let col_chars = text[line_start..clamp_to_char(text, cursor)]
        .chars()
        .count();
    let target_line = (line as isize + delta).clamp(0, lines as isize - 1) as usize;
    let target_start = starts.get(target_line).copied().unwrap_or(text.len());
    let target_end = line_content_end(text, target_start);
    let target_str = &text[target_start..target_end];
    let mut idx = 0usize;
    for (i, (byte_idx, _)) in target_str.char_indices().enumerate() {
        if i == col_chars {
            idx = byte_idx;
            break;
        }
        idx = byte_idx
            + target_str[byte_idx..]
                .chars()
                .next()
                .map_or(0, char::len_utf8);
    }
    if col_chars >= target_str.chars().count() {
        idx = target_str.len();
    }
    target_start + idx
}

fn windowed_galley_with_marks(
    base: Arc<egui::Galley>,
    slice_text: &str,
    slice_start: usize,
    slice_end: usize,
    marks: Option<&SearchHighlights<'_>>,
    theme: &Theme,
) -> Arc<egui::Galley> {
    let Some(marks) = marks else {
        return base;
    };
    if marks.is_empty() {
        return base;
    }
    let first = marks.matches.partition_point(|m| m.end <= slice_start);
    let mut local_matches: Vec<Range<usize>> = Vec::new();
    let mut local_active: Option<usize> = None;
    for (idx, m) in marks.matches.iter().enumerate().skip(first) {
        if m.start >= slice_end {
            break;
        }
        let s = m.start.max(slice_start).saturating_sub(slice_start);
        let e = m.end.min(slice_end).saturating_sub(slice_start);
        if s < e && slice_text.is_char_boundary(s) && slice_text.is_char_boundary(e) {
            if marks.active == Some(idx) {
                local_active = Some(local_matches.len());
            }
            local_matches.push(s..e);
        }
    }
    if local_matches.is_empty() {
        return base;
    }
    let active = local_active.unwrap_or(usize::MAX);
    let local = SearchHighlights::new(&local_matches, active, marks.doc_id, marks.revision);
    crate::rich::source_galley_with_highlights(
        &base,
        slice_text,
        &local,
        0..slice_text.len(),
        theme,
    )
    .unwrap_or(base)
}

fn is_editor_event(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::Text(_)
            | egui::Event::Key { .. }
            | egui::Event::Copy
            | egui::Event::Cut
            | egui::Event::Paste(_)
            | egui::Event::Ime(_)
    )
}

/// Render the source editor pane.
pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    sync: &mut SyncState,
    parse_service: &ParseService,
    search: &SearchHighlights<'_>,
) {
    doc.sync_source_mirror();
    if use_windowed_source(doc) {
        show_windowed(ui, theme, typography, doc, sync, parse_service, search);
        return;
    }
    let p = &theme.palette;
    let pane_rect = ui.max_rect();
    ui.painter().rect_filled(pane_rect, 0.0, p.bg_editor);

    let size = typography.source_font_size;
    let line_height = size * 1.62;
    let pane_width = ui.available_width();
    let col_width = (pane_width - 72.0).clamp(240.0, 1120.0);
    let left_margin = ((pane_width - col_width) * 0.5).max(20.0);

    // Programmatic scroll target, computed from last frame's galley. Direct
    // requests (outline/search) are exact bytes; sync reports may carry a
    // fraction through a tall block.
    let mut applied_target = false;
    let mut target_offset: Option<f32> = None;
    let target_ready = doc.source.galley_rev == doc.source.mirror_rev
        && doc.source.last_galley.is_some()
        && doc.source.viewport.is_some();
    if target_ready {
        let pending = sync.pending_target(ViewKind::Source);
        let direct = doc.source.scroll_to_byte;
        if pending.is_some() || direct.is_some() {
            let target_byte = match (pending, direct) {
                (Some(target), _) => {
                    doc.source.scroll_to_byte = None;
                    let _ = sync.take_pending_target(ViewKind::Source);
                    crate::sync::byte_for_anchor(&doc.parsed, &doc.source.mirror, target.anchor)
                }
                (None, Some(byte)) => {
                    doc.source.scroll_to_byte = None;
                    liltmd_core::text::clamp_offset(&doc.source.mirror, byte)
                }
                (None, None) => 0,
            };
            if let (Some(galley), Some(viewport)) =
                (doc.source.last_galley.clone(), doc.source.viewport)
            {
                let char_idx = byte_to_char_index(
                    &doc.source.mirror,
                    target_byte.min(doc.source.mirror.len()),
                );
                let pos = galley.pos_from_cursor(CCursor::new(char_idx));
                let galley_top_in_content =
                    doc.source.last_scroll_offset + (doc.source.galley_pos.y - viewport.top());
                let y = galley_top_in_content + pos.min.y - 10.0;
                target_offset = Some(y.max(0.0));
                applied_target = true;
            }
        }
    }

    let gutter_w = if typography.source_line_numbers {
        let digits = doc.source.line_count.max(1).to_string().len().max(2);
        (digits as f32 * size * 0.62 + 26.0).max(46.0)
    } else {
        0.0
    };
    let wrap_width = if typography.source_wrap {
        (col_width - gutter_w - 8.0).max(120.0)
    } else {
        f32::INFINITY
    };

    let scroll_id = egui::Id::new(("source-scroll", doc.doc.id));
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    if let Some(y) = target_offset {
        scroll = scroll.vertical_scroll_offset(y);
    }

    let want_focus = std::mem::take(&mut doc.source.focus_requested);

    let active_search = if search.is_current(doc.doc.id, doc.doc.revision()) && !search.is_empty() {
        Some(search)
    } else {
        None
    };
    let mut visible_range = if active_search.is_some() {
        let text = &doc.source.mirror;
        if let (Some(g), Some(vp)) = (doc.source.last_galley.as_ref(), doc.source.viewport) {
            let margin = (vp.height() * 0.5).max(240.0);
            let offset = target_offset.unwrap_or(doc.source.last_scroll_offset);
            let base_y = vp.top() + offset - doc.source.galley_pos.y;
            let top_y = (base_y - margin).max(0.0);
            let bottom_y = (base_y + vp.height() + margin).max(0.0);
            let top_char = g.cursor_from_pos(Vec2::new(0.0, top_y)).index.0;
            let bottom_char = g.cursor_from_pos(Vec2::new(0.0, bottom_y)).index.0;
            let start = char_index_to_byte(text, top_char);
            let end = char_index_to_byte(text, bottom_char);
            start.min(end)..start.max(end)
        } else {
            0..text.len()
        }
    } else {
        0..0
    };
    if let Some(marks) = active_search {
        if let Some(m) = marks.active.and_then(|idx| marks.matches.get(idx)) {
            visible_range.start = visible_range.start.min(m.start);
            visible_range.end = visible_range.end.max(m.end);
        }
    }
    let mirrored = sync.selection.mirror(Pane::Source);
    let style = ui.style().clone();
    let apply_marks = |base: Arc<egui::Galley>, text: &str| -> Arc<egui::Galley> {
        let mut painted = active_search
            .and_then(|marks| {
                crate::rich::source_galley_with_highlights(
                    &base,
                    text,
                    marks,
                    visible_range.clone(),
                    theme,
                )
            })
            .unwrap_or(base);
        if let Some(bytes) = &mirrored {
            let chars = byte_to_char_index(text, bytes.start)..byte_to_char_index(text, bytes.end);
            crate::selection::paint(&mut painted, &style.visuals, chars);
        }
        painted
    };

    let output = scroll.show(ui, |ui| {
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_editor);
        let inner = ui
            .horizontal_top(|ui| {
                ui.add_space(left_margin);
                ui.vertical(|ui| {
                    ui.set_width(col_width);
                    ui.add_space(18.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(gutter_w);
                        let mirror = &mut doc.source.mirror;
                        let code_cache = &mut doc.source.code_cache;
                        let style_cache = &mut doc.source.style_cache;
                        let galley_cache = &mut doc.source.galley_cache;
                        let parsed_rev_key = doc.parsed_rev;
                        let dark_key = theme.is_dark();
                        let mut layouter = |ui: &Ui,
                                            buf: &dyn egui::TextBuffer,
                                            wrap_width: f32|
                         -> Arc<egui::Galley> {
                            let text = buf.as_str();
                            let text_hash = liltmd_core::text::fnv1a64(text.as_bytes());
                            let wrap_bits = wrap_width.to_bits();
                            let size_bits = typography.source_font_size.to_bits();
                            if let Some(c) = galley_cache.as_ref() {
                                if c.text_hash == text_hash
                                    && c.wrap_bits == wrap_bits
                                    && c.size_bits == size_bits
                                    && c.parsed_rev == parsed_rev_key
                                    && c.dark == dark_key
                                {
                                    return apply_marks(Arc::clone(&c.galley), text);
                                }
                            }
                            let job = live_source_job(
                                text,
                                &doc.parsed_text,
                                &doc.parsed,
                                theme,
                                typography,
                                code_cache,
                                style_cache,
                                wrap_width,
                                0..text.len(),
                            );
                            let galley = ui.fonts_mut(|f| f.layout_job(job));
                            *galley_cache = Some(crate::doc::SourceGalleyCache {
                                text_hash,
                                wrap_bits,
                                size_bits,
                                parsed_rev: parsed_rev_key,
                                dark: dark_key,
                                galley: Arc::clone(&galley),
                            });
                            apply_marks(galley, text)
                        };
                        let editor_id = egui::Id::new(("source-editor", doc.doc.id));
                        let edit = egui::TextEdit::multiline(mirror)
                            .id(editor_id)
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::symmetric(6, 0))
                            .desired_width(if typography.source_wrap {
                                wrap_width
                            } else {
                                col_width - gutter_w
                            })
                            .desired_rows(1)
                            .lock_focus(true)
                            .layouter(&mut layouter);
                        let out = edit.show(ui);
                        if want_focus {
                            out.response.request_focus();
                        }
                        out
                    })
                    .inner
                })
                .inner
            })
            .inner;
        ui.add_space(60.0);
        inner
    });

    let edit_out = output.inner;
    let viewport = output.inner_rect;
    let offset = output.state.offset();
    let galley = edit_out.galley.clone();
    let galley_pos = edit_out.galley_pos;

    // Commit edits made through egui's TextEdit as a minimal transaction.
    let response_changed = edit_out.response.changed();
    let mut structure_changed = false;
    if response_changed {
        let old = doc.doc.text();
        let new = doc.source.mirror.clone();
        if let Some(diff) = Transaction::minimal_diff(&old, &new) {
            let inserted_chars = diff.text.chars().count();
            let replaced_chars = old
                .get(diff.start..diff.end)
                .map(|s| s.chars().count())
                .unwrap_or(0);
            let (label, merge_key) =
                if diff.start == diff.end && inserted_chars == 1 && !diff.text.contains('\n') {
                    ("Typing", Some("typing"))
                } else if diff.text.is_empty() && replaced_chars == 1 {
                    ("Delete", Some("backspace"))
                } else if diff.text.is_empty() && replaced_chars > 0 {
                    ("Delete", None)
                } else if inserted_chars > 1 && replaced_chars == 0 {
                    ("Insert", None)
                } else {
                    ("Edit", None)
                };
            let mut tx = Transaction::new(label).edit(diff);
            if let Some(key) = merge_key {
                tx = tx.merge_key(key);
            }
            match doc.doc.apply(tx) {
                Ok(_) => {
                    doc.source.mirror_rev = doc.doc.revision();
                    crate::rich::trim_code_cache(
                        &mut doc.source.code_cache,
                        doc.parsed.blocks.len(),
                    );
                    doc.refresh_parse(parse_service);
                    doc.refresh_source_line_index();
                    structure_changed = true;
                }
                Err(err) => {
                    log::warn!("source edit rejected: {err}");
                    let mut text = String::new();
                    doc.doc.write_to(&mut text);
                    doc.source.mirror = text;
                    doc.source.mirror_rev = doc.doc.revision();
                }
            }
        }
    }

    // Cursor position in bytes.
    let selected = crate::selection::editor_bytes(&edit_out, &doc.source.mirror, 0);
    sync.selection.report(ui, Pane::Source, selected);
    if let Some(range) = &edit_out.cursor_range {
        let idx = range.primary.index.0;
        doc.source.cursor = char_index_to_byte(&doc.source.mirror, idx);
    }

    doc.source.last_galley = Some(galley.clone());
    doc.source.galley_pos = galley_pos;
    doc.source.galley_rev = doc.source.mirror_rev;
    doc.source.viewport = Some(viewport);

    // The galley's screen origin already includes the scroll offset.
    let top_local_y = (viewport.top() - galley_pos.y).max(0.0);
    let bottom_local_y = (viewport.bottom() - galley_pos.y).max(0.0);
    let top_char = galley
        .cursor_from_pos(Vec2::new(0.0, top_local_y + 1.0))
        .index
        .0;
    let bottom_char = galley
        .cursor_from_pos(Vec2::new(0.0, bottom_local_y - 1.0))
        .index
        .0;
    let top_byte = char_index_to_byte(&doc.source.mirror, top_char);
    let bottom_byte = char_index_to_byte(&doc.source.mirror, bottom_char);

    // The caret belongs to a visual row, not necessarily the numbered row.
    let clip = viewport.intersect(pane_rect);
    let painter = ui.painter().with_clip_rect(clip);
    if let Some(range) = edit_out
        .cursor_range
        .filter(|r| r.is_empty() && edit_out.response.has_focus())
    {
        let caret = galley
            .pos_from_cursor(range.primary)
            .translate(galley_pos.to_vec2());
        paint_caret_row(&painter, theme, galley_pos.x, col_width - gutter_w, caret);
    }
    let cursor_line = line_of_offset(
        &doc.source.line_starts,
        doc.source.cursor.min(doc.source.mirror.len()),
    );
    if typography.source_line_numbers {
        let first_line = line_of_offset(&doc.source.line_starts, top_byte);
        let last_line = (line_of_offset(&doc.source.line_starts, bottom_byte) + 1)
            .min(doc.source.line_starts.len().saturating_sub(1));
        let number_color = p.text_tertiary;
        let current_color = p.accent_text;
        let font = FontId::new(size - 2.5, fonts::mono());
        for line in first_line..=last_line {
            let line_start = doc
                .source
                .line_starts
                .get(line)
                .copied()
                .unwrap_or(doc.source.mirror.len());
            let char_idx = byte_to_char_index(&doc.source.mirror, line_start);
            let pos = galley.pos_from_cursor(CCursor::new(char_idx));
            let y = galley_pos.y + pos.min.y;
            if y + line_height < viewport.top() || y > viewport.bottom() {
                continue;
            }
            let active = line == cursor_line && edit_out.response.has_focus();
            let galley_num = painter.layout_no_wrap(
                format!("{}", line + 1),
                font.clone(),
                if active { current_color } else { number_color },
            );
            let x = galley_pos.x - 14.0 - galley_num.size().x;
            painter.galley(
                Pos2::new(x, y + (line_height - galley_num.size().y) * 0.5),
                galley_num,
                number_color,
            );
        }
    }

    // Report scroll position to the sync controller unless this frame's scroll
    // was programmatic or caused by typing. Normalize to the containing
    // block's start plus progress so tall blocks map consistently to the
    // block-based views.
    let top_anchor = crate::sync::anchor_for_byte(&doc.parsed, &doc.source.mirror, top_byte);
    if applied_target {
        sync.arm_following(ViewKind::Source, top_anchor);
    }
    let scroll_delta = (offset.y - doc.source.last_scroll_offset).abs();
    if !applied_target && !structure_changed && scroll_delta > 0.75 {
        sync.report_anchor(ViewKind::Source, top_anchor);
    }
    doc.source.last_scroll_offset = offset.y;
    doc.source.top_byte = top_byte;
}

fn paint_caret_row(painter: &egui::Painter, theme: &Theme, text_x: f32, width: f32, caret: Rect) {
    let row = Rect::from_min_size(
        Pos2::new(text_x - 6.0, caret.top()),
        Vec2::new(width, caret.height()),
    );
    painter.rect_filled(
        row,
        theme.radius(3),
        crate::widgets::with_alpha(theme.palette.accent, 0x0C),
    );
    painter.rect_filled(
        Rect::from_center_size(row.left_center(), Vec2::new(2.0, row.height() * 0.65)),
        theme.radius(1),
        theme.palette.accent_text,
    );
}

#[derive(Clone, Debug)]
struct WindowChunk {
    range: Range<usize>,
    line: usize,
    top: f32,
    height: f32,
    whole_line: bool,
}

#[allow(clippy::too_many_arguments)]
fn build_chunks_for_lines(
    ui: &Ui,
    font: &FontId,
    text: &str,
    line_starts: &[usize],
    line_tops: &[f32],
    line_heights: &[f32],
    first_line: usize,
    last_line: usize,
    rev: u64,
    style_key: u64,
    wrap_bits: u32,
    size_bits: u32,
    dark: bool,
    row_h: f32,
    char_width: f32,
    wrap_width: f32,
    cache: &mut BlockHeightCache,
) -> Vec<WindowChunk> {
    let mut chunks = Vec::new();
    let text_len = text.len();
    ui.fonts_mut(|fonts| {
        let mut widths = std::collections::HashMap::new();
        let mut glyph_width = |c: char| {
            *widths
                .entry(c)
                .or_insert_with(|| fonts.glyph_width(font, c))
        };
        for line in first_line..=last_line {
            let range = line_byte_range(line_starts, line, text_len);
            if range.is_empty() {
                continue;
            }
            let line_top = line_tops.get(line).copied().unwrap_or(0.0);
            let line_height = line_heights.get(line).copied().unwrap_or(row_h);
            let ranges = split_line_chunks(text, range.start, range.end);
            if ranges.len() == 1 {
                chunks.push(WindowChunk {
                    range: ranges[0].clone(),
                    line,
                    top: line_top,
                    height: line_height,
                    whole_line: true,
                });
            } else {
                let mut top = line_top;
                for range in ranges {
                    let height = cached_or_estimate_chunk_height(
                        cache,
                        text,
                        &range,
                        rev,
                        style_key,
                        wrap_bits,
                        size_bits,
                        dark,
                        row_h,
                        char_width,
                        wrap_width,
                        &mut glyph_width,
                    );
                    chunks.push(WindowChunk {
                        range,
                        line,
                        top,
                        height,
                        whole_line: false,
                    });
                    top += height;
                }
            }
        }
    });
    chunks
}

fn select_chunk_window(
    chunks: &[WindowChunk],
    sel_top: f32,
    sel_bottom: f32,
) -> Option<(usize, usize)> {
    if chunks.is_empty() {
        return None;
    }
    let mut first = None;
    let mut last = None;
    for (idx, chunk) in chunks.iter().enumerate() {
        if chunk.range.is_empty() {
            continue;
        }
        let bottom = chunk.top + chunk.height.max(1.0);
        if bottom >= sel_top && chunk.top <= sel_bottom {
            if first.is_none() {
                first = Some(idx);
            }
            last = Some(idx);
        }
    }
    if first.is_none() {
        let center = (sel_top + sel_bottom) * 0.5;
        let mut best = 0usize;
        let mut best_distance = f32::INFINITY;
        for (idx, chunk) in chunks.iter().enumerate() {
            if chunk.range.is_empty() {
                continue;
            }
            let chunk_center = chunk.top + chunk.height.max(1.0) * 0.5;
            let distance = (chunk_center - center).abs();
            if distance < best_distance {
                best_distance = distance;
                best = idx;
            }
        }
        first = Some(best);
        last = Some(best);
    }
    let mut first = first?;
    let mut last = last?;
    let mut bytes: usize = chunks[first..=last]
        .iter()
        .map(|chunk| chunk.range.end.saturating_sub(chunk.range.start))
        .sum();
    let center = (sel_top + sel_bottom) * 0.5;
    while bytes > SOURCE_WINDOW_MAX_BYTES && first < last {
        let first_dist = (chunks[first].top - center).abs();
        let last_bottom = chunks[last].top + chunks[last].height;
        let last_dist = (last_bottom - center).abs();
        if first_dist > last_dist {
            bytes = bytes.saturating_sub(
                chunks[first]
                    .range
                    .end
                    .saturating_sub(chunks[first].range.start),
            );
            first += 1;
        } else {
            bytes = bytes.saturating_sub(
                chunks[last]
                    .range
                    .end
                    .saturating_sub(chunks[last].range.start),
            );
            last -= 1;
        }
    }
    Some((first, last))
}

struct WindowOutcome {
    galley: Arc<egui::Galley>,
    galley_pos: Pos2,
    slice_start: usize,
    slice_end: usize,
    content_viewport: Rect,
    slice_top_content: f32,
    line_updates: Vec<(usize, f32)>,
}

fn move_selection_cursor(
    text: &str,
    cursor: &mut usize,
    selection: &mut Option<(usize, usize)>,
    new_cursor: usize,
    extend: bool,
) {
    let new_cursor = clamp_to_char(text, new_cursor);
    if extend {
        let anchor = selection_anchor(*cursor, *selection).unwrap_or(*cursor);
        *selection = if anchor == new_cursor {
            None
        } else {
            Some((anchor.min(new_cursor), anchor.max(new_cursor)))
        };
    } else {
        *selection = None;
    }
    *cursor = new_cursor;
}

fn handle_window_events(
    ui: &Ui,
    doc: &mut OpenDoc,
    parse_service: &ParseService,
    galley: &Arc<egui::Galley>,
    slice_start: usize,
    old_slice_text: &str,
    events: &[egui::Event],
    page_height: f32,
) -> bool {
    let mut cursor = clamp_to_char(&doc.source.mirror, doc.source.cursor);
    let mut selection = doc
        .source
        .selection
        .map(|(s, e)| {
            (
                clamp_to_char(&doc.source.mirror, s),
                clamp_to_char(&doc.source.mirror, e),
            )
        })
        .filter(|(s, e)| s < e);
    let row_h = galley
        .rows
        .first()
        .map(|r| r.size.y)
        .filter(|h| *h > 0.0)
        .unwrap_or(20.0);
    let mut edited = false;

    for event in events {
        match event {
            egui::Event::Text(inserted) => {
                if inserted.is_empty() {
                    continue;
                }
                let (s, e) = selection.unwrap_or((cursor, cursor));
                let replaced = doc.source.mirror[s..e].chars().count();
                let (label, merge) = edit_labels(inserted, replaced, s == e);
                if apply_source_replacement(doc, parse_service, s..e, inserted, label, merge) {
                    cursor = clamp_to_char(&doc.source.mirror, s + inserted.len());
                    selection = None;
                    edited = true;
                }
            }
            egui::Event::Copy => {
                if let Some((s, e)) = selection {
                    ui.ctx().copy_text(doc.source.mirror[s..e].to_string());
                }
            }
            egui::Event::Cut => {
                if let Some((s, e)) = selection {
                    ui.ctx().copy_text(doc.source.mirror[s..e].to_string());
                    let replaced = doc.source.mirror[s..e].chars().count();
                    let (label, merge) = edit_labels("", replaced, false);
                    if apply_source_replacement(doc, parse_service, s..e, "", label, merge) {
                        cursor = clamp_to_char(&doc.source.mirror, s);
                        selection = None;
                        edited = true;
                    }
                }
            }
            egui::Event::Paste(inserted) => {
                if inserted.is_empty() {
                    continue;
                }
                let (s, e) = selection.unwrap_or((cursor, cursor));
                let replaced = doc.source.mirror[s..e].chars().count();
                let (label, merge) = edit_labels(inserted, replaced, s == e);
                if apply_source_replacement(doc, parse_service, s..e, inserted, label, merge) {
                    cursor = clamp_to_char(&doc.source.mirror, s + inserted.len());
                    selection = None;
                    edited = true;
                }
            }
            egui::Event::Ime(egui::ImeEvent::Commit(inserted)) => {
                if inserted.is_empty() {
                    continue;
                }
                let (s, e) = selection.unwrap_or((cursor, cursor));
                let replaced = doc.source.mirror[s..e].chars().count();
                let (label, merge) = edit_labels(inserted, replaced, s == e);
                if apply_source_replacement(doc, parse_service, s..e, inserted, label, merge) {
                    cursor = clamp_to_char(&doc.source.mirror, s + inserted.len());
                    selection = None;
                    edited = true;
                }
            }
            egui::Event::Ime(egui::ImeEvent::DeleteSurrounding {
                before_chars,
                after_chars,
            }) => {
                let mut s = cursor;
                for _ in 0..*before_chars {
                    s = prev_char_boundary(&doc.source.mirror, s);
                }
                let mut e = cursor;
                for _ in 0..*after_chars {
                    e = next_char_boundary(&doc.source.mirror, e);
                }
                if s < e {
                    let replaced = doc.source.mirror[s..e].chars().count();
                    let (label, merge) = edit_labels("", replaced, false);
                    if apply_source_replacement(doc, parse_service, s..e, "", label, merge) {
                        cursor = s;
                        selection = None;
                        edited = true;
                    }
                }
            }
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let command = modifiers.command;
                let shift = modifiers.shift;
                if command {
                    match key {
                        egui::Key::A => {
                            let len = doc.source.mirror.len();
                            cursor = len;
                            selection = if len > 0 { Some((0, len)) } else { None };
                        }
                        egui::Key::C => {
                            if let Some((s, e)) = selection {
                                ui.ctx().copy_text(doc.source.mirror[s..e].to_string());
                            }
                        }
                        egui::Key::X => {
                            if let Some((s, e)) = selection {
                                ui.ctx().copy_text(doc.source.mirror[s..e].to_string());
                                let replaced = doc.source.mirror[s..e].chars().count();
                                let (label, merge) = edit_labels("", replaced, false);
                                if apply_source_replacement(
                                    doc,
                                    parse_service,
                                    s..e,
                                    "",
                                    label,
                                    merge,
                                ) {
                                    cursor = clamp_to_char(&doc.source.mirror, s);
                                    selection = None;
                                    edited = true;
                                }
                            }
                        }
                        egui::Key::Home | egui::Key::End => {
                            let target = if *key == egui::Key::Home {
                                0
                            } else {
                                doc.source.mirror.len()
                            };
                            move_selection_cursor(
                                &doc.source.mirror,
                                &mut cursor,
                                &mut selection,
                                target,
                                shift,
                            );
                        }
                        _ => {}
                    }
                    continue;
                }
                match key {
                    egui::Key::Backspace => {
                        let (s, e) = if let Some((s, e)) = selection {
                            (s, e)
                        } else if cursor > 0 {
                            (prev_char_boundary(&doc.source.mirror, cursor), cursor)
                        } else {
                            continue;
                        };
                        let replaced = doc.source.mirror[s..e].chars().count();
                        let (label, merge) = edit_labels("", replaced, false);
                        if apply_source_replacement(doc, parse_service, s..e, "", label, merge) {
                            cursor = clamp_to_char(&doc.source.mirror, s);
                            selection = None;
                            edited = true;
                        }
                    }
                    egui::Key::Delete => {
                        let (s, e) = if let Some((s, e)) = selection {
                            (s, e)
                        } else if cursor < doc.source.mirror.len() {
                            (cursor, next_char_boundary(&doc.source.mirror, cursor))
                        } else {
                            continue;
                        };
                        let replaced = doc.source.mirror[s..e].chars().count();
                        let (label, merge) = edit_labels("", replaced, false);
                        if apply_source_replacement(doc, parse_service, s..e, "", label, merge) {
                            cursor = clamp_to_char(&doc.source.mirror, s);
                            selection = None;
                            edited = true;
                        }
                    }
                    egui::Key::Enter | egui::Key::Tab => {
                        let inserted = if *key == egui::Key::Enter { "\n" } else { "\t" };
                        let (s, e) = selection.unwrap_or((cursor, cursor));
                        let replaced = doc.source.mirror[s..e].chars().count();
                        let (label, merge) = edit_labels(inserted, replaced, s == e);
                        if apply_source_replacement(
                            doc,
                            parse_service,
                            s..e,
                            inserted,
                            label,
                            merge,
                        ) {
                            cursor = clamp_to_char(&doc.source.mirror, s + inserted.len());
                            selection = None;
                            edited = true;
                        }
                    }
                    egui::Key::ArrowLeft => {
                        let new_cursor = if !shift {
                            selection.map(|(s, _)| s).unwrap_or_else(|| {
                                if cursor > 0 {
                                    prev_char_boundary(&doc.source.mirror, cursor)
                                } else {
                                    0
                                }
                            })
                        } else if cursor > 0 {
                            prev_char_boundary(&doc.source.mirror, cursor)
                        } else {
                            0
                        };
                        move_selection_cursor(
                            &doc.source.mirror,
                            &mut cursor,
                            &mut selection,
                            new_cursor,
                            shift,
                        );
                    }
                    egui::Key::ArrowRight => {
                        let new_cursor = if !shift {
                            selection
                                .map(|(_, e)| e)
                                .unwrap_or_else(|| next_char_boundary(&doc.source.mirror, cursor))
                        } else {
                            next_char_boundary(&doc.source.mirror, cursor)
                        };
                        move_selection_cursor(
                            &doc.source.mirror,
                            &mut cursor,
                            &mut selection,
                            new_cursor,
                            shift,
                        );
                    }
                    egui::Key::ArrowUp | egui::Key::ArrowDown => {
                        let dir = if *key == egui::Key::ArrowUp { -1 } else { 1 };
                        // After an edit the layout's byte offsets may split a UTF-8 character.
                        let slice_ok = !edited
                            && doc
                                .source
                                .mirror
                                .get(slice_start..slice_start + old_slice_text.len())
                                == Some(old_slice_text);
                        let mut new_cursor = None;
                        if slice_ok
                            && cursor >= slice_start
                            && cursor <= slice_start + old_slice_text.len()
                        {
                            let local_char =
                                byte_to_char_index(old_slice_text, cursor - slice_start);
                            let pos = galley.pos_from_cursor(CCursor::new(local_char));
                            let y = if dir < 0 {
                                pos.min.y - row_h * 0.5
                            } else {
                                pos.max.y + row_h * 0.5
                            };
                            let idx = galley.cursor_from_pos(Vec2::new(pos.min.x, y)).index.0;
                            let target = slice_start + char_index_to_byte(old_slice_text, idx);
                            if target != cursor {
                                new_cursor = Some(target);
                            }
                        }
                        let target =
                            new_cursor.unwrap_or_else(|| vertical_target(doc, cursor, dir));
                        move_selection_cursor(
                            &doc.source.mirror,
                            &mut cursor,
                            &mut selection,
                            target,
                            shift,
                        );
                    }
                    egui::Key::Home | egui::Key::End => {
                        let text = &doc.source.mirror;
                        let line =
                            line_of_offset(&doc.source.line_starts, clamp_to_char(text, cursor));
                        let line_start = doc
                            .source
                            .line_starts
                            .get(line)
                            .copied()
                            .unwrap_or(text.len());
                        let target = if *key == egui::Key::Home {
                            line_start
                        } else {
                            line_content_end(text, line_start)
                        };
                        move_selection_cursor(
                            &doc.source.mirror,
                            &mut cursor,
                            &mut selection,
                            target,
                            shift,
                        );
                    }
                    egui::Key::PageUp | egui::Key::PageDown => {
                        let dir = if *key == egui::Key::PageUp { -1 } else { 1 };
                        let steps = ((page_height / row_h.max(1.0)).floor() as isize).max(1);
                        let target = vertical_target(doc, cursor, dir * steps);
                        move_selection_cursor(
                            &doc.source.mirror,
                            &mut cursor,
                            &mut selection,
                            target,
                            shift,
                        );
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    doc.source.cursor = clamp_to_char(&doc.source.mirror, cursor);
    doc.source.selection = selection;
    edited
}

fn show_windowed(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    sync: &mut SyncState,
    parse_service: &ParseService,
    search: &SearchHighlights<'_>,
) {
    let p = &theme.palette;
    let pane_rect = ui.max_rect();
    ui.painter().rect_filled(pane_rect, 0.0, p.bg_editor);

    let size = typography.source_font_size;
    let line_height = size * 1.62;
    let pane_width = ui.available_width();
    let col_width = (pane_width - 72.0).clamp(240.0, 1120.0);
    let left_margin = ((pane_width - col_width) * 0.5).max(20.0);
    let gutter_w = if typography.source_line_numbers {
        let digits = doc.source.line_count.max(1).to_string().len().max(2);
        (digits as f32 * size * 0.62 + 26.0).max(46.0)
    } else {
        0.0
    };
    let wrap_width = if typography.source_wrap {
        (col_width - gutter_w - 8.0).max(120.0)
    } else {
        f32::INFINITY
    };

    ensure_line_metrics(ui, theme, typography, doc, wrap_width);
    let row_h = if doc.source.row_height > 0.0 {
        doc.source.row_height
    } else {
        line_height
    };
    let styles = SourceStyles::new(theme, typography);
    let (_, char_width) = base_cell_metrics(ui, &styles);
    let mono_font = FontId::new(styles.base.size, styles.base.family.clone());
    let style_key = source_style_key(theme, typography.source_font_size);
    let wrap_bits = wrap_width.to_bits();
    let size_bits = typography.source_font_size.to_bits();
    let dark_key = theme.is_dark();
    let mirror_rev = doc.source.mirror_rev;

    let mut applied_target = false;
    let mut target_offset: Option<f32> = None;
    let target_ready = doc.source.viewport.is_some()
        && doc.source.heights_rev == doc.source.mirror_rev
        && !doc.source.line_tops.is_empty();
    if target_ready {
        let pending = sync.pending_target(ViewKind::Source);
        let direct = doc.source.scroll_to_byte;
        if pending.is_some() || direct.is_some() {
            let target_byte = match (pending, direct) {
                (Some(target), _) => {
                    doc.source.scroll_to_byte = None;
                    let _ = sync.take_pending_target(ViewKind::Source);
                    crate::sync::byte_for_anchor(&doc.parsed, &doc.source.mirror, target.anchor)
                }
                (None, Some(byte)) => {
                    doc.source.scroll_to_byte = None;
                    liltmd_core::text::clamp_offset(&doc.source.mirror, byte)
                }
                (None, None) => 0,
            };
            let target_byte =
                clamp_to_char(&doc.source.mirror, target_byte.min(doc.source.mirror.len()));
            let line_count = doc.source.line_starts.len().max(1);
            let line = line_of_offset(&doc.source.line_starts, target_byte).min(line_count - 1);
            let mirror_len = doc.source.mirror.len();
            let line_range = line_byte_range(&doc.source.line_starts, line, mirror_len);
            if line_range.end.saturating_sub(line_range.start) > SOURCE_CHUNK_BYTES
                && !wrap_width.is_finite()
            {
                let top = doc.source.line_tops.get(line).copied().unwrap_or(0.0);
                target_offset = Some((18.0 + top - 10.0).max(0.0));
            } else if line_range.end.saturating_sub(line_range.start) > SOURCE_CHUNK_BYTES {
                let chunks = build_chunks_for_lines(
                    ui,
                    &mono_font,
                    &doc.source.mirror,
                    &doc.source.line_starts,
                    &doc.source.line_tops,
                    &doc.source.line_heights,
                    line,
                    line,
                    mirror_rev,
                    style_key,
                    wrap_bits,
                    size_bits,
                    dark_key,
                    row_h,
                    char_width,
                    wrap_width,
                    &mut doc.source.block_heights,
                );
                let mut top = doc.source.line_tops.get(line).copied().unwrap_or(0.0);
                for chunk in &chunks {
                    if target_byte < chunk.range.end {
                        break;
                    }
                    top += chunk.height;
                }
                target_offset = Some((18.0 + top - 10.0).max(0.0));
            } else {
                // The margin exposes the previous line, so its overscan must also
                // be measured before we position the destination.
                let first_line = line.saturating_sub(SOURCE_LINE_OVERSCAN + 1);
                let last_line = (line + SOURCE_LINE_OVERSCAN).min(line_count - 1);
                measure_line_window(
                    ui, theme, typography, doc, wrap_width, first_line, last_line, row_h,
                );
                let top = doc.source.line_tops.get(line).copied().unwrap_or(0.0);
                target_offset = Some((18.0 + top - 10.0).max(0.0));
            }
            applied_target = true;
        }
    }
    let total_text_height = *doc.source.line_tops.last().unwrap_or(&0.0);

    let scroll_id = egui::Id::new(("source-scroll", doc.doc.id));
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    if let Some(y) = target_offset {
        scroll = scroll.vertical_scroll_offset(y);
    }

    let want_focus = std::mem::take(&mut doc.source.focus_requested);
    let active_search = if search.is_current(doc.doc.id, doc.doc.revision()) && !search.is_empty() {
        Some(search)
    } else {
        None
    };
    let editor_id = egui::Id::new(("source-editor", doc.doc.id));
    let parsed_rev_key = doc.parsed_rev;

    let output = scroll.show_viewport(ui, |ui, content_viewport| {
        let content_height = (18.0 + total_text_height + 60.0).max(content_viewport.height());
        ui.set_height(content_height);
        let mirror = &doc.source.mirror;
        let line_starts = &doc.source.line_starts;
        let line_tops = &doc.source.line_tops;
        let top_y_text = (content_viewport.min.y - 18.0).max(0.0);
        let bottom_y_text = (content_viewport.max.y - 18.0).max(0.0);
        let sel_top = (top_y_text - SOURCE_OVERSCAN_PX).max(0.0);
        let sel_bottom = bottom_y_text + SOURCE_OVERSCAN_PX;
        let line_count = line_starts.len().max(1);
        let rough_first = line_at_y(line_tops, sel_top).min(line_count - 1);
        let rough_last = line_at_y(line_tops, sel_bottom).min(line_count - 1);
        let mut chunks = Vec::new();
        let (sel_first, sel_last) = if wrap_width.is_finite() {
            chunks = build_chunks_for_lines(
                ui,
                &mono_font,
                mirror,
                line_starts,
                line_tops,
                &doc.source.line_heights,
                rough_first,
                rough_last,
                mirror_rev,
                style_key,
                wrap_bits,
                size_bits,
                dark_key,
                row_h,
                char_width,
                wrap_width,
                &mut doc.source.block_heights,
            );
            if chunks.is_empty() {
                let start = line_starts
                    .get(rough_first)
                    .copied()
                    .unwrap_or(mirror.len())
                    .min(mirror.len());
                let top = line_tops.get(rough_first).copied().unwrap_or(0.0);
                chunks.push(WindowChunk {
                    range: start..start,
                    line: rough_first,
                    top,
                    height: row_h,
                    whole_line: true,
                });
            }
            select_chunk_window(&chunks, sel_top, sel_bottom).unwrap_or((0, 0))
        } else {
            let start = line_starts
                .get(rough_first)
                .copied()
                .unwrap_or(mirror.len())
                .min(mirror.len());
            let mut end = if rough_last + 1 < line_starts.len() {
                line_starts[rough_last + 1].min(mirror.len())
            } else {
                mirror.len()
            }
            .max(start);
            let cap = if rough_first == rough_last {
                SOURCE_CHUNK_BYTES
            } else {
                SOURCE_WINDOW_MAX_BYTES
            };
            if end.saturating_sub(start) > cap {
                let mut capped = liltmd_core::text::floor_char_boundary(
                    mirror,
                    start.saturating_add(cap).min(mirror.len()),
                );
                if capped > start
                    && capped < end
                    && mirror.as_bytes()[capped - 1] == b'\r'
                    && mirror.as_bytes()[capped] == b'\n'
                {
                    capped -= 1;
                }
                end = capped.max(start);
            }
            for line in rough_first..=rough_last {
                let line_range = line_byte_range(line_starts, line, mirror.len());
                let clip_start = line_range.start.max(start);
                let clip_end = line_range.end.min(end);
                if clip_start < clip_end {
                    chunks.push(WindowChunk {
                        range: clip_start..clip_end,
                        line,
                        top: line_tops.get(line).copied().unwrap_or(0.0),
                        height: doc.source.line_heights.get(line).copied().unwrap_or(row_h),
                        whole_line: clip_start == line_range.start && clip_end == line_range.end,
                    });
                }
                if line_range.end >= end || line_range.end >= mirror.len() {
                    break;
                }
            }
            if chunks.is_empty() {
                let top = line_tops.get(rough_first).copied().unwrap_or(0.0);
                chunks.push(WindowChunk {
                    range: start..start,
                    line: rough_first,
                    top,
                    height: row_h,
                    whole_line: true,
                });
            }
            (0, chunks.len() - 1)
        };
        let slice_start = chunks[sel_first].range.start;
        let slice_end = chunks[sel_last].range.end.max(slice_start);
        let slice_text = &mirror[slice_start..slice_end];
        let text_hash = source_slice_hash(slice_start, style_key, slice_text);
        let cached = doc.source.galley_cache.as_ref().filter(|c| {
            c.text_hash == text_hash
                && c.wrap_bits == wrap_bits
                && c.size_bits == size_bits
                && c.parsed_rev == parsed_rev_key
                && c.dark == dark_key
        });
        let base_galley = if let Some(c) = cached {
            Arc::clone(&c.galley)
        } else {
            let job = live_source_job(
                mirror,
                &doc.parsed_text,
                &doc.parsed,
                theme,
                typography,
                &mut doc.source.code_cache,
                &mut doc.source.style_cache,
                wrap_width,
                slice_start..slice_end,
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            doc.source.galley_cache = Some(crate::doc::SourceGalleyCache {
                text_hash,
                wrap_bits,
                size_bits,
                parsed_rev: parsed_rev_key,
                dark: dark_key,
                galley: Arc::clone(&galley),
            });
            galley
        };
        let galley = windowed_galley_with_marks(
            base_galley,
            slice_text,
            slice_start,
            slice_end,
            active_search,
            theme,
        );
        let mut groups: Vec<(usize, usize)> = Vec::new();
        let mut group_start = sel_first;
        for idx in sel_first..=sel_last {
            let ends_newline = mirror[chunks[idx].range.clone()].ends_with('\n');
            if ends_newline || idx == sel_last {
                groups.push((group_start, idx));
                group_start = idx + 1;
            }
        }
        let measured_heights = if groups.is_empty() {
            Vec::new()
        } else {
            line_heights_from_galley(&galley, groups.len(), row_h)
        };
        let mut segments: Vec<(usize, f32, f32, bool)> = Vec::with_capacity(groups.len());
        let mut line_updates: Vec<(usize, f32)> = Vec::new();
        let mut segment_top = 0.0f32;
        for (gi, &(first_idx, last_idx)) in groups.iter().enumerate() {
            let height = measured_heights.get(gi).copied().unwrap_or(row_h);
            let line = chunks[first_idx].line;
            let paints_number =
                chunks[first_idx].range.start == line_starts.get(line).copied().unwrap_or(0);
            segments.push((line, segment_top, height, paints_number));
            segment_top += height;
            if first_idx == last_idx && chunks[first_idx].whole_line {
                line_updates.push((line, height));
            } else {
                let count = last_idx - first_idx + 1;
                let old_sum: f32 = chunks[first_idx..=last_idx]
                    .iter()
                    .map(|chunk| chunk.height.max(0.0))
                    .sum();
                let factor = if old_sum > 0.0 {
                    height / old_sum
                } else {
                    height / count as f32
                };
                let mut remaining = height.max(0.01);
                for (offset, chunk) in chunks[first_idx..=last_idx].iter_mut().enumerate() {
                    let is_last = offset + first_idx == last_idx;
                    let chunk_range = chunk.range.clone();
                    let share = if is_last {
                        remaining.max(0.01)
                    } else {
                        (chunk.height.max(0.0) * factor).clamp(0.01, remaining.max(0.01))
                    };
                    remaining = (remaining - share).max(0.0);
                    chunk.height = share;
                    store_chunk_height(
                        &mut doc.source.block_heights,
                        &chunk_range,
                        mirror_rev,
                        style_key,
                        wrap_bits,
                        size_bits,
                        dark_key,
                        share,
                    );
                }
                let total: f32 = chunks
                    .iter()
                    .filter(|chunk| chunk.line == line)
                    .map(|chunk| chunk.height)
                    .sum();
                line_updates.push((line, total));
            }
        }

        let slice_top_content = 18.0 + chunks[sel_first].top;
        let content_origin = ui.max_rect().min;
        let galley_pos = Pos2::new(
            content_origin.x + left_margin + gutter_w + 6.0,
            content_origin.y + slice_top_content,
        );
        let clip = ui.clip_rect().intersect(pane_rect);
        let painter = ui.painter().with_clip_rect(clip);

        let interact_rect = Rect::from_min_size(
            galley_pos - Vec2::new(6.0, 0.0),
            Vec2::new(col_width - gutter_w, galley.size().y),
        );
        let response = ui
            .interact(interact_rect, editor_id, egui::Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Text);
        response.widget_info(|| {
            egui::WidgetInfo::text_edit(ui.is_enabled(), slice_text, slice_text, "")
        });
        let pressed =
            response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
        let dragging = response.dragged_by(egui::PointerButton::Primary)
            || response.drag_stopped_by(egui::PointerButton::Primary);
        if want_focus || pressed || response.clicked() {
            response.request_focus();
        }
        if let Some(pos) = response
            .interact_pointer_pos()
            .filter(|_| pressed || dragging || response.clicked())
        {
            let hit = galley.cursor_from_pos(pos - galley_pos);
            let byte = slice_start + char_index_to_byte(slice_text, hit.index.0);
            doc.source.prefer_next_row = hit.prefer_next_row;
            if response.double_clicked() {
                let range = word_range_at(mirror, byte);
                doc.source.cursor = range.end;
                doc.source.selection = (!range.is_empty()).then_some((range.start, range.end));
            } else {
                // Crossing the drag threshold extends the original press, never re-anchors it.
                let extend = dragging || ui.input(|i| i.modifiers.shift);
                move_selection_cursor(
                    mirror,
                    &mut doc.source.cursor,
                    &mut doc.source.selection,
                    byte,
                    extend,
                );
            }
        }
        let cursor = clamp_to_char(mirror, doc.source.cursor);
        let cursor_line = line_of_offset(line_starts, cursor);
        let focused_now = response.has_focus();
        if typography.source_line_numbers {
            let number_color = p.text_tertiary;
            let current_color = p.accent_text;
            let font = FontId::new(size - 2.5, fonts::mono());
            for &(line, seg_top, h, paints_number) in &segments {
                if !paints_number {
                    continue;
                }
                let y = galley_pos.y + seg_top;
                if y + h < content_viewport.min.y + content_origin.y
                    || y > content_viewport.max.y + content_origin.y
                {
                    continue;
                }
                let active = line == cursor_line && focused_now;
                let galley_num = painter.layout_no_wrap(
                    format!("{}", line + 1),
                    font.clone(),
                    if active { current_color } else { number_color },
                );
                let x = galley_pos.x - 14.0 - galley_num.size().x;
                painter.galley(
                    Pos2::new(x, y + (line_height - galley_num.size().y) * 0.5),
                    galley_num,
                    number_color,
                );
            }
        }

        let mut painted = Arc::clone(&galley);
        let selected = doc
            .source
            .selection
            .filter(|_| ui.memory(|m| m.has_focus(editor_id)))
            .map(|(s, e)| s..e);
        sync.selection.report(ui, Pane::Source, selected.clone());
        if let Some(bytes) = selected.or_else(|| sync.selection.mirror(Pane::Source)) {
            let (s, e) = (bytes.start, bytes.end);
            let s = clamp_to_char(mirror, s).clamp(slice_start, slice_end);
            let e = clamp_to_char(mirror, e).clamp(slice_start, slice_end);
            if s < e {
                let local_s = byte_to_char_index(slice_text, s - slice_start);
                let local_e = byte_to_char_index(slice_text, e - slice_start);
                crate::selection::paint(&mut painted, ui.visuals(), local_s..local_e);
            }
        }
        painter.galley(galley_pos, painted, p.text_primary);
        if focused_now
            && doc.source.selection.is_none()
            && (slice_start..=slice_end).contains(&cursor)
        {
            let mut local = CCursor::new(byte_to_char_index(slice_text, cursor - slice_start));
            local.prefer_next_row = doc.source.prefer_next_row;
            let rect = galley
                .pos_from_cursor(local)
                .translate(galley_pos.to_vec2());
            paint_caret_row(&painter, theme, galley_pos.x, col_width - gutter_w, rect);
            egui::text_selection::visuals::paint_text_cursor(
                ui,
                &painter,
                rect.expand2(Vec2::new(0.5, 0.0)),
                0.0,
            );
        }

        WindowOutcome {
            galley,
            galley_pos,
            slice_start,
            slice_end,
            content_viewport,
            slice_top_content,
            line_updates,
        }
    });

    let outcome = output.inner;
    let viewport = output.inner_rect;
    let offset = output.state.offset();
    apply_line_updates(doc, &outcome.line_updates, row_h);

    let slice_start = outcome.slice_start.min(doc.source.mirror.len());
    let slice_end = outcome
        .slice_end
        .min(doc.source.mirror.len())
        .max(slice_start);
    let old_slice_text = &doc.source.mirror[slice_start..slice_end];
    let top_local_y = (outcome.content_viewport.min.y - outcome.slice_top_content).max(0.0);
    let top_char = outcome
        .galley
        .cursor_from_pos(Vec2::new(0.0, top_local_y + 1.0))
        .index
        .0;
    let top_byte =
        (slice_start + char_index_to_byte(old_slice_text, top_char)).min(doc.source.mirror.len());
    let top_byte = clamp_to_char(&doc.source.mirror, top_byte);

    let mut structure_changed = false;
    let focused = ui.memory(|m| m.has_focus(editor_id));
    if focused {
        let events: Vec<egui::Event> = ui.input(|i| {
            i.events
                .iter()
                .filter(|e| is_editor_event(e))
                .cloned()
                .collect()
        });
        if !events.is_empty() {
            ui.input_mut(|i| i.events.retain(|e| !is_editor_event(e)));
            structure_changed = handle_window_events(
                ui,
                doc,
                parse_service,
                &outcome.galley,
                slice_start,
                &outcome.galley.job.text,
                &events,
                viewport.height(),
            );
            if structure_changed {
                ui.ctx().request_repaint();
            }
        }
    }

    doc.source.last_galley = None;
    doc.source.galley_pos = outcome.galley_pos;
    doc.source.galley_rev = u64::MAX;
    doc.source.viewport = Some(viewport);
    doc.source.top_byte = top_byte;

    let top_anchor = crate::sync::anchor_for_byte(&doc.parsed, &doc.source.mirror, top_byte);
    if applied_target {
        sync.arm_following(ViewKind::Source, top_anchor);
    }
    let scroll_delta = (offset.y - doc.source.last_scroll_offset).abs();
    if !applied_target && !structure_changed && scroll_delta > 0.75 {
        sync.report_anchor(ViewKind::Source, top_anchor);
    }
    doc.source.last_scroll_offset = offset.y;
}

/// Compute the column width used for the source editor (exposed for tests).
pub fn column_width(available: f32) -> f32 {
    (available - 72.0).clamp(240.0, 1120.0)
}

/// Unused placeholder to keep Align imported for future gutter work.
#[allow(dead_code)]
fn _align_marker() -> Align {
    Align::LEFT
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ResolvedTheme, Theme, TypographySettings};

    fn build(text: &str, cache: &mut StyleCache, code: &mut crate::rich::CodeCache) -> LayoutJob {
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let parsed = liltmd_core::parse_markdown(text);
        build_markdown_job_range(
            text,
            Some(&parsed),
            &theme,
            &typo,
            code,
            cache,
            700.0,
            0..text.len(),
        )
    }

    fn assert_same_job(actual: &LayoutJob, expected: &LayoutJob) {
        assert_eq!(actual.text, expected.text);
        assert_eq!(actual.sections, expected.sections);
        assert_eq!(actual.wrap.max_width, expected.wrap.max_width);
    }

    #[test]
    fn pending_windows_preserve_exact_utf8_slices() {
        let snapshot = "é\n\n# Title\n\n例";
        let parsed = liltmd_core::parse_markdown(snapshot);
        let theme = Theme::new(ResolvedTheme::Dark);
        let typo = TypographySettings::default();
        let mut code = crate::rich::CodeCache::new();
        let mut styles = StyleCache::new();
        for text in ["xé\n\n# Title\n\n例", "\n# Title\n\n例", "月\r\n例"] {
            for (start, _) in text.char_indices() {
                let job = live_source_job(
                    text,
                    snapshot,
                    &parsed,
                    &theme,
                    &typo,
                    &mut code,
                    &mut styles,
                    300.0,
                    start..text.len(),
                );
                assert_eq!(job.text, &text[start..]);
            }
        }
    }

    #[test]
    fn style_cache_matches_fresh_build_after_edits() {
        let text1 = "# Title\n\nIntro with **bold** and `code`.\n\n- item one\n- item two\n\n```rust\nfn main() {}\n```\n\n> quote\n";
        let mut cache = StyleCache::new();
        let mut code = crate::rich::CodeCache::new();
        let a = build(text1, &mut cache, &mut code);
        assert!(!cache.is_empty());

        // Edit the first paragraph: the title, list, code and quote are reused
        // from cache; the resulting job must equal one built from scratch.
        let text2 = text1.replace("Intro with", "A changed intro with");
        let cached = build(&text2, &mut cache, &mut code);
        let mut fresh_cache = StyleCache::new();
        let mut fresh_code = crate::rich::CodeCache::new();
        let fresh = build(&text2, &mut fresh_cache, &mut fresh_code);
        assert_same_job(&cached, &fresh);

        // Shifting block positions (insert a new block at the top) must also
        // produce the same job as a fresh build.
        let text3 = format!("## New heading\n\n{text2}");
        let cached = build(&text3, &mut cache, &mut code);
        let mut fresh_cache = StyleCache::new();
        let fresh = build(&text3, &mut fresh_cache, &mut fresh_code);
        assert_same_job(&cached, &fresh);

        // Undoing back to the original text.
        let cached = build(text1, &mut cache, &mut code);
        assert_same_job(&cached, &a);
    }

    #[test]
    fn deep_code_window_tracks_changed_comment_scope_and_exact_bytes() {
        let theme = Theme::new(ResolvedTheme::Dark);
        let mut code = crate::rich::CodeCache::new();
        let mut styles = StyleCache::new();
        for (open, name, expected) in [
            ("/*", "one", TokenKind::Comment),
            ("/*", "two", TokenKind::Comment),
            ("//", "two", TokenKind::Keyword),
        ] {
            let body = "// café\r\n".repeat(150);
            let text = format!("```rust\r\n{open}\r\n{body}fn {name}() {{}}\r\n\r\n*/\r\n```\r\n");
            let range = text.find("fn ").unwrap()..text.find("*/").unwrap();
            let job = build_markdown_job_range(
                &text,
                Some(&liltmd_core::parse_markdown(&text)),
                &theme,
                &TypographySettings::default(),
                &mut code,
                &mut styles,
                600.0,
                range.clone(),
            );
            assert_eq!(job.text, text[range]);
            assert_eq!(job.sections[0].format.color, theme.syntax.color(expected));
        }
    }

    #[test]
    fn range_job_matches_fresh_build_and_covers_slice() {
        let text = "# Title\n\npara one with **bold**\n\n```rust\nfn main() {}\n```\n\n- a\n- b\n\nlast para\n";
        let parsed = liltmd_core::parse_markdown(text);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let starts = liltmd_core::text::line_starts(text);
        let start = starts[2];
        let end = starts.get(9).copied().unwrap_or(text.len());
        let mut cache = StyleCache::new();
        let mut code = crate::rich::CodeCache::new();
        let full = build_markdown_job_range(
            text,
            Some(&parsed),
            &theme,
            &typo,
            &mut code,
            &mut cache,
            700.0,
            0..text.len(),
        );
        assert_eq!(full.text, text);
        let slice = build_markdown_job_range(
            text,
            Some(&parsed),
            &theme,
            &typo,
            &mut code,
            &mut cache,
            700.0,
            start..end,
        );
        assert_eq!(slice.text, text[start..end]);
        let covered: usize = slice
            .sections
            .iter()
            .map(|s| s.byte_range.end.0 - s.byte_range.start.0)
            .sum();
        assert_eq!(covered, slice.text.len());
        let mut fresh_cache = StyleCache::new();
        let mut fresh_code = crate::rich::CodeCache::new();
        let fresh = build_markdown_job_range(
            text,
            Some(&parsed),
            &theme,
            &typo,
            &mut fresh_code,
            &mut fresh_cache,
            700.0,
            start..end,
        );
        assert_same_job(&slice, &fresh);
    }

    #[test]
    fn vertical_target_preserves_character_column() {
        let doc = OpenDoc::new_untitled("alpha\nb\nlonger line\n");
        let target = vertical_target(&doc, 3, 1);
        assert_eq!(target, doc.source.line_starts[1] + 1);
        let target = vertical_target(&doc, 3, 2);
        assert_eq!(target, doc.source.line_starts[2] + 3);
    }

    #[test]
    fn window_events_edit_document_and_selection() {
        egui::__run_test_ui(|ui| {
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let service = ParseService::start();
            let mut doc = OpenDoc::new_untitled("alpha\nbeta\ngamma");
            let text = doc.source.mirror.clone();
            let parsed = liltmd_core::parse_markdown(&text);
            let mut cache = StyleCache::new();
            let mut code = crate::rich::CodeCache::new();
            let job = build_markdown_job_range(
                &text,
                Some(&parsed),
                &theme,
                &typo,
                &mut code,
                &mut cache,
                500.0,
                0..text.len(),
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let key = |key: egui::Key, modifiers: egui::Modifiers| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            doc.source.cursor = 5;
            assert!(handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                0,
                &text,
                &[egui::Event::Text("X".into())],
                300.0,
            ));
            assert_eq!(doc.source.mirror, "alphaX\nbeta\ngamma");
            assert_eq!(doc.doc.text(), "alphaX\nbeta\ngamma");
            assert_eq!(doc.source.cursor, 6);
            assert_eq!(doc.source.line_starts, doc.parsed.lines);

            let text = doc.source.mirror.clone();
            handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                0,
                &text,
                &[key(egui::Key::Backspace, egui::Modifiers::NONE)],
                300.0,
            );
            assert_eq!(doc.source.mirror, "alpha\nbeta\ngamma");
            assert_eq!(doc.source.cursor, 5);

            let text = doc.source.mirror.clone();
            handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                0,
                &text,
                &[
                    key(egui::Key::ArrowRight, egui::Modifiers::SHIFT),
                    key(egui::Key::Backspace, egui::Modifiers::NONE),
                ],
                300.0,
            );
            assert_eq!(doc.source.mirror, "alphabeta\ngamma");
            assert_eq!(doc.source.selection, None);

            let text = doc.source.mirror.clone();
            handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                0,
                &text,
                &[
                    key(egui::Key::A, egui::Modifiers::COMMAND),
                    egui::Event::Text("Z".into()),
                ],
                300.0,
            );
            assert_eq!(doc.source.mirror, "Z");
            assert_eq!(doc.doc.text(), "Z");
            assert_eq!(doc.source.cursor, 1);
        });
    }

    #[test]
    fn window_events_apply_every_mixed_input_event_and_undo() {
        egui::__run_test_ui(|ui| {
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let service = ParseService::start();
            let original = "alpha";
            let mut doc = OpenDoc::new_untitled(original);
            let text = doc.source.mirror.clone();
            let parsed = liltmd_core::parse_markdown(&text);
            let mut cache = StyleCache::new();
            let mut code = crate::rich::CodeCache::new();
            let job = build_markdown_job_range(
                &text,
                Some(&parsed),
                &theme,
                &typo,
                &mut code,
                &mut cache,
                500.0,
                0..text.len(),
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let key = |key: egui::Key, modifiers: egui::Modifiers| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            doc.source.cursor = original.len();
            assert!(handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                0,
                &text,
                &[
                    egui::Event::Text("a".into()),
                    egui::Event::Text("b".into()),
                    key(egui::Key::Enter, egui::Modifiers::NONE),
                    egui::Event::Text("é".into()),
                    key(egui::Key::Backspace, egui::Modifiers::NONE),
                    egui::Event::Text("?".into()),
                ],
                300.0,
            ));
            let expected = "alphaab\n?";
            assert_eq!(doc.source.mirror, expected);
            assert_eq!(doc.doc.text(), expected);
            assert_eq!(doc.source.cursor, expected.len());
            assert_eq!(doc.source.selection, None);
            while doc.doc.undo().is_some() {}
            assert_eq!(doc.doc.text(), original);
            while doc.doc.redo().is_some() {}
            assert_eq!(doc.doc.text(), expected);
            // The previous slice end now falls inside the inserted character.
            let mut doc = OpenDoc::new_untitled(original);
            doc.source.cursor = original.len() - 1;
            handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                0,
                &text,
                &[
                    egui::Event::Text("é".into()),
                    key(egui::Key::ArrowUp, egui::Modifiers::NONE),
                ],
                300.0,
            );
            assert_eq!(doc.doc.text(), "alphéa");
        });
    }

    #[test]
    fn window_events_command_home_end_jump_to_document_edges() {
        egui::__run_test_ui(|ui| {
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let service = ParseService::start();
            let mut doc = OpenDoc::new_untitled("alpha\nbeta\ngamma");
            let text = doc.source.mirror.clone();
            let parsed = liltmd_core::parse_markdown(&text);
            let mut cache = StyleCache::new();
            let mut code = crate::rich::CodeCache::new();
            let job = build_markdown_job_range(
                &text,
                Some(&parsed),
                &theme,
                &typo,
                &mut code,
                &mut cache,
                500.0,
                0..text.len(),
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let key = |key: egui::Key, modifiers: egui::Modifiers| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            doc.source.cursor = 5;
            handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                0,
                &text,
                &[key(egui::Key::End, egui::Modifiers::COMMAND)],
                300.0,
            );
            assert_eq!(doc.source.cursor, text.len());
            handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                0,
                &text,
                &[key(egui::Key::Home, egui::Modifiers::COMMAND)],
                300.0,
            );
            assert_eq!(doc.source.cursor, 0);
            assert_eq!(doc.source.selection, None);
        });
    }

    #[test]
    fn line_metrics_match_full_galley_after_edit() {
        egui::__run_test_ui(|ui| {
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let service = ParseService::start();
            let mut doc = OpenDoc::new_untitled(
                "# Title\n\nFirst paragraph with enough words to wrap across more than one row when the width is small.\n\nSecond paragraph.\n",
            );
            ensure_line_metrics(ui, &theme, &typo, &mut doc, 240.0);
            assert_eq!(
                doc.source.line_tops.len(),
                doc.source.line_heights.len() + 1
            );
            assert_eq!(
                *doc.source.line_tops.last().unwrap(),
                doc.source.line_heights.iter().sum::<f32>()
            );

            let at = doc.source.mirror.len() - 1;
            let edit = Transaction::new("edit").edit(liltmd_core::TextEdit::insert(
                at,
                " and more words that wrap",
            ));
            doc.doc.apply(edit).unwrap();
            doc.source
                .mirror
                .insert_str(at, " and more words that wrap");
            doc.source.mirror_rev = doc.doc.revision();
            doc.refresh_parse(&service);
            doc.refresh_source_line_index();
            ensure_line_metrics(ui, &theme, &typo, &mut doc, 240.0);
            assert_eq!(
                doc.source.line_tops.len(),
                doc.source.line_heights.len() + 1
            );
            assert_eq!(
                *doc.source.line_tops.last().unwrap(),
                doc.source.line_heights.iter().sum::<f32>()
            );

            let edited = doc.source.mirror.clone();
            let parsed = liltmd_core::parse_markdown(&edited);
            let mut cache = StyleCache::new();
            let mut code = crate::rich::CodeCache::new();
            let job = build_markdown_job_range(
                &edited,
                Some(&parsed),
                &theme,
                &typo,
                &mut code,
                &mut cache,
                240.0,
                0..edited.len(),
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let total = *doc.source.line_tops.last().unwrap();
            assert!(
                (total - galley.size().y).abs() < 0.5,
                "metrics height {total} vs full galley {}",
                galley.size().y
            );
        });
    }

    #[test]
    fn line_metrics_total_matches_full_galley_height() {
        egui::__run_test_ui(|ui| {
            let text = "---\ntitle: Test\n---\n\n# Heading\n\nParagraph with **bold** and a [link](https://example.com) long enough to wrap across several visual rows at a narrow width.\n\n- item one\n- item two\n  - nested\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n> quoted line\n\n| A | B |\n| - | - |\n| 1 | 2 |\n\n$$\nx^2 + y^2\n$$\n\n<div>raw html</div>\n\nLast line.\n";
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let wrap = 260.0;
            let mut doc = OpenDoc::new_untitled(text);
            ensure_line_metrics(ui, &theme, &typo, &mut doc, wrap);
            let parsed = liltmd_core::parse_markdown(text);
            let mut cache = StyleCache::new();
            let mut code = crate::rich::CodeCache::new();
            let job = build_markdown_job_range(
                text,
                Some(&parsed),
                &theme,
                &typo,
                &mut code,
                &mut cache,
                wrap,
                0..text.len(),
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let total = *doc.source.line_tops.last().unwrap();
            assert!(
                (total - galley.size().y).abs() < 0.5,
                "metrics height {total} vs full galley {}",
                galley.size().y
            );
        });
    }

    #[test]
    fn windowed_marks_shift_global_ranges_to_slice() {
        egui::__run_test_ui(|ui| {
            let text = "zero\nTARGET\nmore TARGET\n";
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let parsed = liltmd_core::parse_markdown(text);
            let start = text.find("TARGET").unwrap();
            let end = start + "TARGET\n".len();
            let mut cache = StyleCache::new();
            let mut code = crate::rich::CodeCache::new();
            let job = build_markdown_job_range(
                text,
                Some(&parsed),
                &theme,
                &typo,
                &mut code,
                &mut cache,
                500.0,
                start..end,
            );
            let base = ui.fonts_mut(|f| f.layout_job(job));
            let second = text.rfind("TARGET").unwrap();
            let matches = vec![start..start + 6, second..second + 6];
            let marks = SearchHighlights::new(&matches, 0, Some(1), 1);
            let slice_text = &text[start..end];
            let painted = windowed_galley_with_marks(
                Arc::clone(&base),
                slice_text,
                start,
                end,
                Some(&marks),
                &theme,
            );
            assert!(!Arc::ptr_eq(&base, &painted));
            let local_match = 0.."TARGET".len();
            let local_marks =
                SearchHighlights::new(std::slice::from_ref(&local_match), 0, Some(1), 1);
            let expected = crate::rich::source_galley_with_highlights(
                &base,
                slice_text,
                &local_marks,
                0..slice_text.len(),
                &theme,
            )
            .expect("expected local highlight");
            assert_eq!(painted.rows.len(), expected.rows.len());
            for (got, want) in painted.rows.iter().zip(&expected.rows) {
                assert_eq!(got.visuals.mesh.vertices, want.visuals.mesh.vertices);
                assert_eq!(got.visuals.mesh.indices, want.visuals.mesh.indices);
            }
        });
    }

    #[test]
    fn style_cache_refreshes_for_new_theme_and_font_size() {
        let text = "# Title\n\nParagraph with **bold**.\n";
        let mut cache = StyleCache::new();
        let mut code = crate::rich::CodeCache::new();
        let _ = build(text, &mut cache, &mut code);
        let parsed = liltmd_core::parse_markdown(text);

        let theme = Theme::new(ResolvedTheme::Light);
        let mut typo = TypographySettings::default();
        typo.source_font_size += 2.0;
        let cached = build_markdown_job_range(
            text,
            Some(&parsed),
            &theme,
            &typo,
            &mut code,
            &mut cache,
            700.0,
            0..text.len(),
        );
        let mut fresh_cache = StyleCache::new();
        let mut fresh_code = crate::rich::CodeCache::new();
        let fresh = build_markdown_job_range(
            text,
            Some(&parsed),
            &theme,
            &typo,
            &mut fresh_code,
            &mut fresh_cache,
            700.0,
            0..text.len(),
        );
        assert_same_job(&cached, &fresh);

        let dark = Theme::new(ResolvedTheme::Dark);
        let cached = build_markdown_job_range(
            text,
            Some(&parsed),
            &dark,
            &TypographySettings::default(),
            &mut code,
            &mut cache,
            700.0,
            0..text.len(),
        );
        let mut fresh_cache = StyleCache::new();
        let mut fresh_code = crate::rich::CodeCache::new();
        let fresh = build_markdown_job_range(
            text,
            Some(&parsed),
            &dark,
            &TypographySettings::default(),
            &mut fresh_code,
            &mut fresh_cache,
            700.0,
            0..text.len(),
        );
        assert_same_job(&cached, &fresh);
    }

    fn large_mixed_text(target_bytes: usize) -> String {
        let mut text = String::new();
        let mut i = 0usize;
        text.push_str("# Large mixed document\n\n");
        while text.len() < target_bytes {
            i += 1;
            text.push_str(&format!(
                "## Section {i}\n\nParagraph {i} with **bold**, *italic*, `inline code`, and a [link](https://example.com/{i}). Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.\n\n"
            ));
            if i.is_multiple_of(11) {
                text.push_str("```rust\nfn main() {}\n```\n\n");
            }
        }
        text.push_str("Final paragraph ending without a newline");
        text
    }

    #[test]
    fn large_document_line_metrics_are_lazy_and_bounded() {
        egui::__run_test_ui(|ui| {
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let text = large_mixed_text(140_000);
            let mut doc = OpenDoc::new_untitled(&text);
            assert!(use_windowed_source(&doc));
            let block_count = doc.parsed.blocks.len();
            assert!(block_count > 100);
            let wrap = 420.0;
            ensure_line_metrics(ui, &theme, &typo, &mut doc, wrap);
            assert_eq!(doc.source.line_heights.len(), doc.source.line_starts.len());
            assert_eq!(
                doc.source.line_tops.len(),
                doc.source.line_heights.len() + 1
            );
            let row_h = doc.source.row_height;
            assert!(row_h > 0.0);
            assert!(doc.source.line_heights.iter().all(|h| *h >= row_h - 0.01));
            assert!(
                doc.source.style_cache.is_empty(),
                "initial metrics styled {} blocks",
                doc.source.style_cache.len()
            );
            assert!(
                doc.source.code_cache.is_empty(),
                "initial metrics highlighted {} code blocks",
                doc.source.code_cache.len()
            );

            let paragraph_byte = doc.source.mirror.find("Paragraph 1 ").unwrap();
            let line = line_of_offset(&doc.source.line_starts, paragraph_byte);
            measure_line_window(
                ui,
                &theme,
                &typo,
                &mut doc,
                wrap,
                line.saturating_sub(2),
                line + 2,
                row_h,
            );
            assert!(doc.source.line_heights[line] > row_h * 1.5);
            assert!(!doc.source.style_cache.is_empty());
            assert!(doc.source.style_cache.len() < block_count / 4);
            assert!(doc.source.code_cache.len() <= 2);
            let total: f32 = doc.source.line_heights.iter().sum();
            assert!((total - doc.source.line_tops.last().copied().unwrap()).abs() < 0.1);
            assert!(
                (doc.source.line_tops[line + 1]
                    - doc.source.line_tops[line]
                    - doc.source.line_heights[line])
                    .abs()
                    < 0.01
            );
        });
    }

    #[test]
    fn large_source_deep_navigation_paints_only_bounded_window() {
        let mut text = large_mixed_text(110_000);
        text.push_str("\n\n");
        text.push_str(&"\t\u{754c}".repeat(180));
        text.push_str(&"\n".repeat(SOURCE_LINE_OVERSCAN + 1));
        let target_byte = text.len();
        text.push_str(&"Destination with wrapped text ".repeat(6));
        text.push_str("\n\n");
        text.push_str(&large_mixed_text(30_000));
        let mut doc = OpenDoc::new_untitled(&text);
        assert!(use_windowed_source(&doc));
        let target_line = line_of_offset(&doc.source.line_starts, target_byte);
        let target_end = doc
            .source
            .line_starts
            .get(target_line + 1)
            .copied()
            .unwrap_or(doc.source.mirror.len());
        let target_text = doc.source.mirror[target_byte..target_end]
            .trim_end_matches(['\r', '\n'])
            .to_string();
        assert!(target_text.len() > 20);
        doc.source.scroll_to_byte = Some(target_byte);

        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let service = ParseService::start();
        let mut sync = SyncState::default();
        let no_matches: [Range<usize>; 0] = [];
        let search = SearchHighlights::new(&no_matches, 0, None, 0);
        let frame = |doc: &mut OpenDoc, sync: &mut SyncState| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(520.0, 640.0))),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                show_windowed(ui, &theme, &typo, doc, sync, &service, &search);
            });
            out.textures_delta.clear();
            out
        };

        let _ = frame(&mut doc, &mut sync);
        assert!(doc.source.viewport.is_some());
        assert_eq!(doc.source.scroll_to_byte, Some(target_byte));
        let output = frame(&mut doc, &mut sync);
        assert_eq!(doc.source.scroll_to_byte, None);
        let top_line = line_of_offset(&doc.source.line_starts, doc.source.top_byte);
        assert!(
            top_line + 4 >= target_line && top_line <= target_line + 4,
            "top_line {top_line}, target_line {target_line}"
        );
        assert!(
            doc.source.line_heights[target_line] > doc.source.row_height,
            "target wrapped line should be measured"
        );
        assert!(doc.source.style_cache.len() < doc.parsed.blocks.len() / 2);
        assert!(doc.source.code_cache.len() <= 3);
        for frame in [output, frame(&mut doc, &mut sync)] {
            let y = frame
                .shapes
                .iter()
                .find_map(|shape| {
                    let egui::Shape::Text(t) = &shape.shape else {
                        return None;
                    };
                    let text = t.galley.text();
                    let byte = text.find(&target_text)?;
                    let cursor = CCursor::new(text[..byte].chars().count());
                    Some(t.pos.y + t.galley.pos_from_cursor(cursor).top() - shape.clip_rect.top())
                })
                .expect("target line not painted");
            assert!((0.0..=16.0).contains(&y), "destination starts at {y}");
        }
    }

    #[test]
    fn large_document_edits_keep_metrics_lazy_and_bounded() {
        egui::__run_test_ui(|ui| {
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let service = ParseService::start();
            let mut doc = OpenDoc::new_untitled(&large_mixed_text(140_000));
            assert!(use_windowed_source(&doc));
            let wrap = 420.0;
            ensure_line_metrics(ui, &theme, &typo, &mut doc, wrap);
            assert!(doc.source.style_cache.is_empty());
            assert!(doc.source.code_cache.is_empty());

            let search_from = doc.source.mirror.len() * 2 / 3;
            let line_start = search_from
                + doc.source.mirror[search_from..]
                    .find("Paragraph ")
                    .expect("target paragraph");
            let line = line_of_offset(&doc.source.line_starts, line_start);
            let first = line.saturating_sub(5);
            let last = (line + 10).min(doc.source.line_starts.len() - 1);
            let slice_start = doc.source.line_starts[first];
            let slice_end = doc
                .source
                .line_starts
                .get(last + 1)
                .copied()
                .unwrap_or(doc.source.mirror.len());
            let old_slice = doc.source.mirror[slice_start..slice_end].to_string();
            let mut cache = StyleCache::new();
            let mut code = crate::rich::CodeCache::new();
            let job = live_source_job(
                &doc.source.mirror,
                &doc.parsed_text,
                &doc.parsed,
                &theme,
                &typo,
                &mut code,
                &mut cache,
                wrap,
                slice_start..slice_end,
            );
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            doc.source.cursor = line_start;
            let before_lines = doc.source.line_starts.len();
            assert!(handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                slice_start,
                &old_slice,
                &[egui::Event::Text("X".into())],
                400.0,
            ));
            assert_eq!(doc.source.mirror.as_bytes()[line_start], b'X');
            assert_eq!(doc.source.mirror, doc.doc.text());
            assert_eq!(doc.source.cursor, line_start + 1);
            assert_eq!(doc.source.line_starts.len(), before_lines);
            let enter = egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            };
            assert!(handle_window_events(
                ui,
                &mut doc,
                &service,
                &galley,
                slice_start,
                &old_slice,
                &[enter],
                400.0,
            ));
            assert_eq!(doc.source.line_starts.len(), before_lines + 1);
            assert_eq!(doc.source.mirror, doc.doc.text());
            ensure_line_metrics(ui, &theme, &typo, &mut doc, wrap);
            assert_eq!(doc.source.line_heights.len(), doc.source.line_starts.len());
            assert_eq!(
                doc.source.line_tops.len(),
                doc.source.line_heights.len() + 1
            );
            let row_h = doc.source.row_height;
            assert!(doc.source.line_heights.iter().all(|h| *h >= row_h - 0.01));
            assert!(doc.source.style_cache.is_empty());
            assert!(doc.source.code_cache.is_empty());
            measure_line_window(
                ui,
                &theme,
                &typo,
                &mut doc,
                wrap,
                line.saturating_sub(2),
                line + 4,
                row_h,
            );
            assert!(!doc.source.style_cache.is_empty());
            assert!(doc.source.style_cache.len() < doc.parsed.blocks.len() / 4);
            assert!(doc.source.line_heights[line + 1] > row_h * 1.5);
            let total: f32 = doc.source.line_heights.iter().sum();
            assert!((total - doc.source.line_tops.last().copied().unwrap()).abs() < 0.1);
        });

        let mut async_doc = OpenDoc::new_untitled(&large_mixed_text(410_000));
        assert!(use_windowed_source(&async_doc));
        egui::__run_test_ui(|ui| {
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let service = ParseService::start();
            let wrap = 420.0;
            ensure_line_metrics(ui, &theme, &typo, &mut async_doc, wrap);
            let before_heights = async_doc.source.line_heights.clone();
            let before_tops = async_doc.source.line_tops.clone();
            let at = async_doc.source.mirror.len() / 2;
            let at = clamp_to_char(&async_doc.source.mirror, at);
            assert!(apply_source_replacement(
                &mut async_doc,
                &service,
                at..at,
                "Q",
                "Typing",
                Some("typing"),
            ));
            assert!(async_doc.parse_pending);
            ensure_line_metrics(ui, &theme, &typo, &mut async_doc, wrap);
            assert_eq!(async_doc.source.line_heights, before_heights);
            assert_eq!(async_doc.source.line_tops, before_tops);
            assert!(async_doc.source.style_cache.is_empty());
            assert!(async_doc.source.code_cache.is_empty());
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn run_windowed_frame(
        ctx: &egui::Context,
        theme: &Theme,
        typo: &TypographySettings,
        doc: &mut OpenDoc,
        sync: &mut SyncState,
        service: &ParseService,
        search: &SearchHighlights<'_>,
        size: Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            show_windowed(ui, theme, typo, doc, sync, service, search);
        });
        out.textures_delta.clear();
        out
    }

    fn max_painted_text_len(out: &egui::FullOutput) -> usize {
        out.shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().len()),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }

    fn key_event(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn virtual_chunks_bound_utf8_crlf_and_cover_line() {
        let mut text = "a".repeat(SOURCE_CHUNK_BYTES - 1);
        text.push_str("\r\n");
        text.push_str(&"é界🙂".repeat(500));
        let chunks = split_line_chunks(&text, 0, text.len());
        assert!(chunks.len() > 2);
        let mut pos = 0usize;
        for chunk in &chunks {
            assert!(chunk.end - chunk.start <= SOURCE_CHUNK_BYTES);
            assert!(text.is_char_boundary(chunk.start));
            assert!(text.is_char_boundary(chunk.end));
            assert_eq!(chunk.start, pos);
            let bytes = text.as_bytes();
            assert!(
                !(chunk.end < bytes.len()
                    && bytes[chunk.end] == b'\n'
                    && bytes[chunk.end - 1] == b'\r'),
                "chunk boundary split CRLF"
            );
            pos = chunk.end;
        }
        assert_eq!(pos, text.len());
        assert_eq!(
            chunks
                .iter()
                .map(|chunk| text[chunk.clone()].to_string())
                .collect::<String>(),
            text
        );
    }

    #[test]
    fn single_long_line_layout_edits_and_navigation_stay_bounded() {
        let lead = "word ".repeat(12_000);
        let marker = "UNIQUEMARKER";
        let mut text = String::new();
        text.push_str(&lead);
        text.push_str(marker);
        text.push(' ');
        text.push_str(&lead);
        assert!(text.len() > 120_000);
        let marker_byte = text.find(marker).unwrap();
        let mut doc = OpenDoc::new_untitled(&text);
        assert!(use_windowed_source(&doc));
        doc.source.focus_requested = true;

        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let service = ParseService::start();
        let mut sync = SyncState::default();
        let no_matches: [Range<usize>; 0] = [];
        let search = SearchHighlights::new(&no_matches, 0, None, 0);
        let size = Vec2::new(520.0, 640.0);

        let out = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        assert!(doc.source.viewport.is_some());
        assert!(max_painted_text_len(&out) <= SOURCE_WINDOW_MAX_BYTES);
        let cached_len = doc
            .source
            .galley_cache
            .as_ref()
            .map(|cache| cache.galley.text().len())
            .unwrap_or(0);
        assert!(cached_len > 0 && cached_len <= SOURCE_WINDOW_MAX_BYTES);
        assert!(doc.source.style_cache.is_empty());
        assert!(doc.source.code_cache.is_empty());
        assert_eq!(doc.source.line_heights.len(), 1);
        assert_eq!(doc.source.line_tops.len(), 2);
        let total: f32 = doc.source.line_heights.iter().sum();
        assert!((total - doc.source.line_tops[1]).abs() < 0.01);
        assert!(out.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::Text(text) if text.galley.rows.len() > 1
        )));

        doc.source.scroll_to_byte = Some(marker_byte);
        let out = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        assert_eq!(doc.source.scroll_to_byte, None);
        assert!(max_painted_text_len(&out) <= SOURCE_WINDOW_MAX_BYTES);
        assert!(out.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::Text(text) if text.galley.text().contains(marker)
        )));

        doc.source.cursor = marker_byte;
        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            vec![key_event(egui::Key::ArrowDown, egui::Modifiers::NONE)],
        );
        assert_ne!(doc.source.cursor, marker_byte);
        assert!(doc.source.cursor > marker_byte);
        assert_eq!(doc.source.selection, None);

        doc.source.cursor = marker_byte;
        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            vec![egui::Event::Text("X".into())],
        );
        let expected = format!(
            "{}X{}{}",
            &text[..marker_byte],
            &text[marker_byte..marker_byte + marker.len()],
            &text[marker_byte + marker.len()..]
        );
        assert_eq!(doc.source.mirror, expected);
        assert_eq!(doc.doc.text(), expected);
        assert_eq!(doc.source.cursor, marker_byte + 1);

        let out = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        assert!(max_painted_text_len(&out) <= SOURCE_WINDOW_MAX_BYTES);
        assert!(doc.source.style_cache.is_empty());
        assert_eq!(doc.source.line_heights.len(), 1);
        assert_eq!(doc.source.line_tops.len(), 2);
        let total: f32 = doc.source.line_heights.iter().sum();
        assert!((total - doc.source.line_tops[1]).abs() < 0.01);
    }

    #[test]
    fn single_long_unicode_crlf_line_edits_and_select_all() {
        let mut text = "é界🙂 ".repeat(12_000);
        text.push_str("\r\n");
        assert!(text.len() > 120_000);
        let at = text.find('🙂').unwrap();
        let original = text.clone();
        let mut doc = OpenDoc::new_untitled(&text);
        assert!(use_windowed_source(&doc));
        assert_eq!(doc.source.line_starts.len(), 2);
        doc.source.focus_requested = true;

        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let service = ParseService::start();
        let mut sync = SyncState::default();
        let no_matches: [Range<usize>; 0] = [];
        let search = SearchHighlights::new(&no_matches, 0, None, 0);
        let size = Vec2::new(520.0, 640.0);

        let out = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        assert!(max_painted_text_len(&out) <= SOURCE_WINDOW_MAX_BYTES);
        assert!(doc.source.style_cache.is_empty());

        doc.source.cursor = at;
        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            vec![egui::Event::Text("Z".into())],
        );
        let expected = format!("{}Z{}", &original[..at], &original[at..]);
        assert_eq!(doc.source.mirror, expected);
        assert!(doc.source.mirror.ends_with("\r\n"));
        assert_eq!(doc.source.cursor, at + 1);
        assert_eq!(doc.doc.text(), expected);

        let out = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        assert!(max_painted_text_len(&out) <= SOURCE_WINDOW_MAX_BYTES);
        assert_eq!(doc.source.line_starts.len(), 2);

        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            vec![key_event(egui::Key::A, egui::Modifiers::COMMAND)],
        );
        assert_eq!(doc.source.selection, Some((0, doc.source.mirror.len())));
        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            vec![egui::Event::Text("new".into())],
        );
        assert_eq!(doc.source.mirror, "new");
        assert_eq!(doc.doc.text(), "new");
        assert_eq!(doc.source.cursor, 3);
    }

    #[test]
    fn single_long_line_no_wrap_keeps_one_row_and_bounds_layout() {
        let text = "word ".repeat(30_000);
        assert!(text.len() > 120_000);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let mut typo = TypographySettings::default();
        typo.source_wrap = false;
        let service = ParseService::start();
        let mut sync = SyncState::default();
        let no_matches: [Range<usize>; 0] = [];
        let search = SearchHighlights::new(&no_matches, 0, None, 0);
        let mut doc = OpenDoc::new_untitled(&text);
        assert!(use_windowed_source(&doc));
        let out = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            Vec2::new(520.0, 640.0),
            Vec::new(),
        );
        let source = out
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(&text.galley),
                _ => None,
            })
            .max_by_key(|galley| galley.text().len())
            .expect("painted source galley");
        assert!(source.text().len() <= SOURCE_CHUNK_BYTES);
        assert_eq!(source.rows.len(), 1);
        assert_eq!(doc.source.line_heights.len(), 1);
        assert!((doc.source.line_heights[0] - doc.source.row_height).abs() < 0.1);
        assert!(doc.source.style_cache.is_empty());
    }

    #[test]
    fn scroll_target_after_long_line_stays_bounded() {
        let mut text = String::from("before\n");
        text.push_str(&"word ".repeat(25_000));
        text.push_str("\r\nafter target line");
        let after_byte = text.find("after target").unwrap();
        assert!(text.len() > 120_000);
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let service = ParseService::start();
        let mut sync = SyncState::default();
        let no_matches: [Range<usize>; 0] = [];
        let search = SearchHighlights::new(&no_matches, 0, None, 0);
        let mut doc = OpenDoc::new_untitled(&text);
        assert!(use_windowed_source(&doc));
        let size = Vec2::new(520.0, 640.0);
        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        doc.source.scroll_to_byte = Some(after_byte);
        let out = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        assert_eq!(doc.source.scroll_to_byte, None);
        assert!(max_painted_text_len(&out) <= SOURCE_WINDOW_MAX_BYTES);
        assert!(out.shapes.iter().any(|shape| matches!(
            &shape.shape,
            egui::Shape::Text(text) if text.galley.text().contains("after target")
        )));
        assert_eq!(doc.source.line_heights.len(), doc.source.line_starts.len());
        let total: f32 = doc.source.line_heights.iter().sum();
        assert!((total - doc.source.line_tops.last().copied().unwrap_or(0.0)).abs() < 0.1);
    }

    #[test]
    fn measure_long_line_window_is_chunk_bounded() {
        egui::__run_test_ui(|ui| {
            let text = "word ".repeat(30_000);
            let theme = Theme::new(ResolvedTheme::Light);
            let typo = TypographySettings::default();
            let wrap = 420.0;
            let mut doc = OpenDoc::new_untitled(&text);
            assert!(use_windowed_source(&doc));
            ensure_line_metrics(ui, &theme, &typo, &mut doc, wrap);
            assert_eq!(doc.source.line_heights.len(), 1);
            let row_h = doc.source.row_height;
            measure_line_window(ui, &theme, &typo, &mut doc, wrap, 0, 0, row_h);
            assert!(doc.source.style_cache.is_empty());
            assert_eq!(doc.source.line_heights.len(), 1);
            assert_eq!(doc.source.line_tops.len(), 2);
            let total: f32 = doc.source.line_heights.iter().sum();
            assert!((total - doc.source.line_tops[1]).abs() < 0.01);
            let chunk_entries = doc
                .source
                .block_heights
                .values()
                .filter(|entry| entry.chunk_rev != 0)
                .count();
            let expected_chunks = text.len().div_ceil(SOURCE_CHUNK_BYTES);
            assert!(chunk_entries <= expected_chunks + 2);
        });
    }

    #[test]
    fn windowed_galley_cache_tracks_same_text_at_different_slice_offsets() {
        let repeated = "fn value() {}\n";
        let mut text = "filler line\n".repeat(80);
        text.push('\n');
        let paragraph_start = text.len();
        text.push_str(&repeated.repeat(120));
        text.push('\n');
        text.push_str("```rust\n");
        let code_start = text.len();
        text.push_str(&repeated.repeat(120));
        text.push_str("```\n\n");
        text.push_str(&"tail filler\n".repeat(1100));
        let paragraph_target = paragraph_start + repeated.len() * 30;
        let code_target = code_start + repeated.len() * 30;

        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let service = ParseService::start();
        let mut sync = SyncState::default();
        let no_matches: [Range<usize>; 0] = [];
        let search = SearchHighlights::new(&no_matches, 0, None, 0);
        let mut doc = OpenDoc::new_untitled(&text);
        assert!(use_windowed_source(&doc));
        let size = Vec2::new(520.0, 640.0);
        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );

        doc.source.scroll_to_byte = Some(paragraph_target);
        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        assert_eq!(doc.source.scroll_to_byte, None);
        let paragraph_galley = doc
            .source
            .galley_cache
            .as_ref()
            .expect("paragraph galley cache")
            .galley
            .clone();

        doc.source.scroll_to_byte = Some(code_target);
        let _ = run_windowed_frame(
            &ctx,
            &theme,
            &typo,
            &mut doc,
            &mut sync,
            &service,
            &search,
            size,
            Vec::new(),
        );
        assert_eq!(doc.source.scroll_to_byte, None);
        let code_galley = doc
            .source
            .galley_cache
            .as_ref()
            .expect("code galley cache")
            .galley
            .clone();
        assert_eq!(paragraph_galley.text(), code_galley.text());
        assert!(!Arc::ptr_eq(&paragraph_galley, &code_galley));
        let keyword = theme.syntax.color(TokenKind::Keyword);
        assert!(!paragraph_galley
            .job
            .sections
            .iter()
            .any(|section| section.format.color == keyword));
        assert!(code_galley
            .job
            .sections
            .iter()
            .any(|section| section.format.color == keyword));
    }
}
