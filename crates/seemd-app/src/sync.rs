//! Synchronized scrolling between the Source, Visual and Preview views.
//!
//! The shared anchor is a byte offset into the document (the topmost visible
//! block or line). When the user scrolls one view it reports its anchor; the
//! other views receive a pending target and scroll to the block containing
//! that offset on their next frame. Programmatic scrolls do not echo back, so
//! the views never fight each other.

use crate::doc::now_ms;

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

#[derive(Debug, Clone)]
pub struct SyncState {
    pub enabled: bool,
    /// Current shared anchor (byte offset).
    pub anchor_byte: usize,
    /// The view that most recently drove the scroll.
    pub driver: Option<ViewKind>,
    pub driver_at_ms: u64,
    pending: [Option<usize>; 3],
    /// Target a view is currently scrolling towards after taking a pending
    /// request; its next report near that target is treated as following.
    following: [Option<usize>; 3],
    /// Last reported anchor per view, used to suppress duplicate reports.
    last_reported: [Option<usize>; 3],
}

impl Default for SyncState {
    fn default() -> Self {
        Self {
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
        if !self.enabled {
            return;
        }
        let idx = kind.index();
        if self.last_reported[idx] == Some(top_byte) {
            return;
        }
        // If the view is landing on a target it was told to scroll to, treat
        // it as following and don't echo the scroll back to the other views.
        if let Some(target) = self.following[idx] {
            self.following[idx] = None;
            if (target as isize - top_byte as isize).abs() < 48 {
                self.last_reported[idx] = Some(top_byte);
                return;
            }
        }
        self.last_reported[idx] = Some(top_byte);
        self.anchor_byte = top_byte;
        self.driver = Some(kind);
        self.driver_at_ms = now_ms();
        for other in [ViewKind::Source, ViewKind::Visual, ViewKind::Preview] {
            if other != kind {
                self.pending[other.index()] = Some(top_byte);
            }
        }
    }

    /// Take the pending scroll target for a view.
    pub fn take_pending(&mut self, kind: ViewKind) -> Option<usize> {
        let idx = kind.index();
        let target = self.pending[idx].take();
        if target.is_some() {
            self.following[idx] = target;
        }
        target
    }

    /// Request that every view scroll to `byte` (outline navigation, search
    /// results, "go to definition" style actions).
    pub fn navigate_to(&mut self, byte: usize) {
        self.anchor_byte = byte;
        for view in [ViewKind::Source, ViewKind::Visual, ViewKind::Preview] {
            self.pending[view.index()] = Some(byte);
        }
        self.last_reported = [None; 3];
    }

    /// Reset sync state (e.g. after switching documents).
    pub fn reset(&mut self, top_byte: usize) {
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

/// Map a byte offset to the topmost block index whose range starts at or
/// before it (clamped to the last block). Used by block-based views.
pub fn block_index_for_byte(
    parsed: &seemd_core::markdown::ParsedDoc,
    byte: usize,
) -> Option<usize> {
    if parsed.blocks.is_empty() {
        return None;
    }
    let idx = parsed
        .blocks
        .partition_point(|b| b.range.start <= byte)
        .saturating_sub(1);
    Some(idx.min(parsed.blocks.len() - 1))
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
        let mut sync = SyncState::default();
        sync.enabled = false;
        sync.report(ViewKind::Preview, 99);
        assert_eq!(sync.take_pending(ViewKind::Source), None);
    }
}
