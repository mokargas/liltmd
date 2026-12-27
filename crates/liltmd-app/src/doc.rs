//! Open document state: the authoritative [`Document`], its cached parse,
//! per-view state and background parsing for large files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{unbounded, Receiver, Sender};
use eframe::egui;
use liltmd_core::files::{self, recovery_key, RecoverySnapshot, RecoveryStore};
use liltmd_core::markdown::{parse_markdown, parse_markdown_incremental, ParsedDoc};
use liltmd_core::stats::doc_stats;
use liltmd_core::{DiskStamp, DocStats, Document};

use crate::config::same_path;

/// Documents up to this size are parsed synchronously on the UI thread so
/// edits reach every view in the same frame. Larger documents are parsed on a
/// background worker and views show the last parsed revision until it lands.
pub const SYNC_PARSE_LIMIT: usize = 400_000;

/// Text supplied to the parse worker. Snapshot requests keep the UI thread
/// copy-free and let the worker materialize the string.
enum ParseInput {
    Text(String),
    Snapshot(liltmd_core::document::TextSnapshot),
}

impl ParseInput {
    fn into_text(self) -> String {
        match self {
            ParseInput::Text(text) => text,
            ParseInput::Snapshot(snapshot) => snapshot.into_text(),
        }
    }
}

/// Background parse request.
struct ParseRequest {
    doc_id: u64,
    revision: u64,
    text: ParseInput,
}

/// Message sent to the background parse worker.
enum ParseMessage {
    Request(ParseRequest),
    Forget(u64),
}

/// Previous snapshot kept by the worker so the next revision can take the
/// conservative incremental fast path. One entry per open document.
struct CachedParse {
    text: Arc<String>,
    parsed: Arc<ParsedDoc>,
}

/// Background parse result.
pub struct ParseResult {
    pub doc_id: u64,
    pub revision: u64,
    pub text: Arc<String>,
    pub parsed: Arc<ParsedDoc>,
    pub stats: DocStats,
}

/// Single background worker that parses large documents and drops stale work.
pub struct ParseService {
    tx: Sender<ParseMessage>,
    rx: Receiver<ParseResult>,
    latest: Arc<Mutex<HashMap<u64, u64>>>,
    shutdown: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl ParseService {
    pub fn start() -> Self {
        let (tx, req_rx) = unbounded::<ParseMessage>();
        let (res_tx, rx) = unbounded::<ParseResult>();
        let latest: Arc<Mutex<HashMap<u64, u64>>> = Arc::new(Mutex::new(HashMap::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let latest_worker = Arc::clone(&latest);
        let shutdown_worker = Arc::clone(&shutdown);
        let handle = std::thread::Builder::new()
            .name("liltmd-parse".into())
            .spawn(move || {
                let mut cache: HashMap<u64, CachedParse> = HashMap::new();
                while let Ok(msg) = req_rx.recv() {
                    if shutdown_worker.load(Ordering::Relaxed) {
                        break;
                    }
                    let mut req = match msg {
                        ParseMessage::Forget(doc_id) => {
                            cache.remove(&doc_id);
                            continue;
                        }
                        ParseMessage::Request(req) => req,
                    };
                    // Coalesce queued requests: only parse the newest text per doc.
                    while let Ok(next) = req_rx.try_recv() {
                        match next {
                            ParseMessage::Forget(doc_id) => {
                                cache.remove(&doc_id);
                            }
                            ParseMessage::Request(newer) => {
                                if newer.doc_id == req.doc_id {
                                    req = newer;
                                } else {
                                    if !Self::is_stale(&latest_worker, &req) {
                                        Self::parse_and_send(req, &res_tx, &mut cache);
                                    }
                                    req = newer;
                                }
                            }
                        }
                    }
                    if Self::is_stale(&latest_worker, &req) {
                        continue;
                    }
                    Self::parse_and_send(req, &res_tx, &mut cache);
                }
            })
            .ok();
        Self {
            tx,
            rx,
            latest,
            shutdown,
            handle,
        }
    }

    fn is_stale(latest: &Arc<Mutex<HashMap<u64, u64>>>, req: &ParseRequest) -> bool {
        latest
            .lock()
            .map(|map| map.get(&req.doc_id).copied().unwrap_or(0) != req.revision)
            .unwrap_or(false)
    }

    fn parse_and_send(
        req: ParseRequest,
        tx: &Sender<ParseResult>,
        cache: &mut HashMap<u64, CachedParse>,
    ) {
        let materialized = req.text.into_text();
        let parsed = Arc::new(match cache.get(&req.doc_id) {
            Some(previous) => {
                parse_markdown_incremental(previous.parsed.as_ref(), &previous.text, &materialized)
            }
            None => parse_markdown(&materialized),
        });
        let stats = doc_stats(&materialized);
        let text = Arc::new(materialized);
        let doc_id = req.doc_id;
        let revision = req.revision;
        cache.insert(
            doc_id,
            CachedParse {
                text: Arc::clone(&text),
                parsed: Arc::clone(&parsed),
            },
        );
        let _ = tx.send(ParseResult {
            doc_id,
            revision,
            text,
            parsed,
            stats,
        });
    }

    pub fn request(&self, doc_id: u64, revision: u64, text: String) {
        self.enqueue(doc_id, revision, ParseInput::Text(text));
    }

    /// Queue a parse from a cheap document snapshot. The worker materializes
    /// the text off the UI thread.
    pub fn request_snapshot(
        &self,
        doc_id: u64,
        revision: u64,
        snapshot: liltmd_core::document::TextSnapshot,
    ) {
        self.enqueue(doc_id, revision, ParseInput::Snapshot(snapshot));
    }

    fn enqueue(&self, doc_id: u64, revision: u64, text: ParseInput) {
        if let Ok(mut map) = self.latest.lock() {
            if map.get(&doc_id).copied() == Some(revision) {
                return;
            }
            map.insert(doc_id, revision);
        }
        let _ = self.tx.send(ParseMessage::Request(ParseRequest {
            doc_id,
            revision,
            text,
        }));
    }

    pub fn try_recv(&self) -> Option<ParseResult> {
        self.rx.try_recv().ok()
    }

    #[cfg(test)]
    pub fn receive_parse(&self) -> ParseResult {
        self.rx
            .recv_timeout(std::time::Duration::from_secs(3))
            .expect("parse result")
    }

    pub fn forget(&self, doc_id: u64) {
        if let Ok(mut map) = self.latest.lock() {
            map.remove(&doc_id);
        }
        let _ = self.tx.send(ParseMessage::Forget(doc_id));
    }
}

impl Drop for ParseService {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        // Dropping the sender wakes the worker; the channel is owned here.
        let (dummy_tx, _) = unbounded::<ParseMessage>();
        let _ = std::mem::replace(&mut self.tx, dummy_tx);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// A recovery snapshot request whose text is still a cheap document snapshot.
/// Metadata and the request timestamp are captured on the UI thread; the
/// document string is materialized on the snapshot worker.
pub struct PendingSnapshot {
    key: String,
    path: Option<PathBuf>,
    title: String,
    text: liltmd_core::document::TextSnapshot,
    saved_at_ms: u64,
    disk_hash: Option<u64>,
    disk_len: Option<u64>,
    disk_mtime_ms: Option<u64>,
    dirty: bool,
}

impl PendingSnapshot {
    fn key(&self) -> &str {
        &self.key
    }

    fn materialize(self) -> RecoverySnapshot {
        RecoverySnapshot {
            key: self.key,
            path: self.path,
            title: self.title,
            text: self.text.into_text(),
            saved_at_ms: self.saved_at_ms,
            disk_hash: self.disk_hash,
            disk_len: self.disk_len,
            disk_mtime_ms: self.disk_mtime_ms,
            dirty: self.dirty,
        }
    }
}

enum SnapshotJob {
    Ready(RecoverySnapshot),
    Pending(PendingSnapshot),
}

impl SnapshotJob {
    fn key(&self) -> &str {
        match self {
            SnapshotJob::Ready(snap) => &snap.key,
            SnapshotJob::Pending(snap) => snap.key(),
        }
    }

    fn materialize(self) -> RecoverySnapshot {
        match self {
            SnapshotJob::Ready(snap) => snap,
            SnapshotJob::Pending(snap) => snap.materialize(),
        }
    }
}

/// Background writer for crash-recovery snapshots. `RecoveryStore::write_snapshot`
/// serializes the whole document to JSON and writes it atomically; on large
/// documents that is several milliseconds of disk I/O that must not happen on
/// the UI thread. Requests are coalesced per document and a snapshot is
/// skipped if it was superseded or cancelled while queued.
struct SnapshotShared {
    seq: u64,
    latest: HashMap<String, u64>,
}

pub struct SnapshotService {
    tx: Option<Sender<(u64, SnapshotJob)>>,
    shared: Arc<Mutex<SnapshotShared>>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl SnapshotService {
    pub fn start(store: RecoveryStore) -> Self {
        let (tx, rx) = unbounded::<(u64, SnapshotJob)>();
        let shared = Arc::new(Mutex::new(SnapshotShared {
            seq: 0,
            latest: HashMap::new(),
        }));
        let shared_worker = Arc::clone(&shared);
        let handle = std::thread::Builder::new()
            .name("liltmd-snapshots".into())
            .spawn(move || {
                let write_if_current = |seq: u64, job: SnapshotJob| {
                    // Materializing the snapshot text is CPU work on the worker;
                    // only the cancellation check and file write need the lock.
                    let snap = job.materialize();
                    // Hold the lock while writing so a cancel/remove issued by
                    // the UI thread is ordered strictly before or after the
                    // file operation, never interleaved with it.
                    let guard = match shared_worker.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    if guard.latest.get(&snap.key).copied() != Some(seq) {
                        return;
                    }
                    if let Err(err) = store.write_snapshot(&snap) {
                        log::warn!("recovery snapshot failed: {err}");
                    }
                };
                while let Ok((seq, mut job)) = rx.recv() {
                    // Coalesce whatever is already queued: for the same document
                    // keep only the newest snapshot; for different documents
                    // write each one (still checking it was not cancelled).
                    let mut current_seq = seq;
                    while let Ok((next_seq, next)) = rx.try_recv() {
                        if next.key() == job.key() {
                            job = next;
                            current_seq = next_seq;
                        } else {
                            write_if_current(current_seq, job);
                            job = next;
                            current_seq = next_seq;
                        }
                    }
                    write_if_current(current_seq, job);
                }
            })
            .ok();
        Self {
            tx: Some(tx),
            shared,
            handle,
        }
    }

    fn enqueue(&self, key: String, job: SnapshotJob) {
        let seq = match self.shared.lock() {
            Ok(mut g) => {
                g.seq += 1;
                let seq = g.seq;
                g.latest.insert(key, seq);
                seq
            }
            Err(_) => return,
        };
        if let Some(tx) = &self.tx {
            let _ = tx.send((seq, job));
        }
    }

    /// Queue a snapshot for background writing. Cheap: moves the snapshot over
    /// a channel; no file I/O or JSON serialization happens on the caller.
    pub fn request(&self, snap: RecoverySnapshot) {
        let key = snap.key.clone();
        self.enqueue(key, SnapshotJob::Ready(snap));
    }

    /// Queue a pending document snapshot. The caller only clones the rope
    /// handle and metadata; text materialization and serialization happen on
    /// the worker.
    pub fn request_pending(&self, snap: PendingSnapshot) {
        let key = snap.key().to_owned();
        self.enqueue(key, SnapshotJob::Pending(snap));
    }

    /// Forget any queued snapshot for `key` so it is not (re)written after the
    /// caller removes the snapshot file (clean save, tab close, discard).
    pub fn cancel(&self, key: &str) {
        if let Ok(mut g) = self.shared.lock() {
            g.latest.remove(key);
        }
    }
}

impl Drop for SnapshotService {
    fn drop(&mut self) {
        // Close the channel so the worker drains its queue and exits, then wait
        // for it so the latest snapshot is on disk before the process ends.
        self.tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// External-change banner state for a document.
#[derive(Debug, Clone, PartialEq)]
pub enum ExternalState {
    Synced,
    /// The file changed on disk while the document is clean; offers reload.
    ChangedOnDisk {
        stamp: DiskStamp,
    },
    /// The file changed on disk while there are unsaved edits (conflict).
    Conflict {
        stamp: DiskStamp,
    },
    /// The file was deleted or moved on disk.
    MissingOnDisk,
    /// The document was saved and is clean, but disk differs from memory
    /// (e.g. reload requested).
    Notify(String),
}

/// Cached laid-out galley for the source editor. Reused across frames when
/// the text, wrap width, font size, parse and theme are unchanged, so idle
/// and scrolling frames skip Markdown styling, inline parsing and text layout.
#[derive(Clone)]
pub struct SourceGalleyCache {
    pub text_hash: u64,
    pub wrap_bits: u32,
    pub size_bits: u32,
    pub parsed_rev: u64,
    pub dark: bool,
    pub galley: Arc<egui::Galley>,
}

/// Source editor per-document state.
pub struct SourceState {
    /// Laid-out galley cache (see [`SourceGalleyCache`]).
    pub galley_cache: Option<SourceGalleyCache>,
    /// Selected byte range in the source editor (start, end).
    pub selection: Option<(usize, usize)>,
    /// Text mirror bound to egui's `TextEdit`. Kept in sync with the document
    /// through the revision log.
    pub mirror: String,
    pub mirror_rev: u64,
    /// Cursor byte offset, updated from the editor each frame.
    pub cursor: usize,
    /// At a soft wrap, the same byte can be at either end of two rows.
    pub prefer_next_row: bool,
    /// Byte offset of the first visible line, for scroll sync.
    pub top_byte: usize,
    /// Fractional scroll offset within the top line (0..1).
    pub top_fraction: f32,
    /// Pending programmatic scroll target (byte offset) requested by sync.
    pub scroll_to_byte: Option<usize>,
    /// Scroll target expressed in line numbers (for outline navigation).
    pub scroll_to_line: Option<usize>,
    /// Cached line highlights for the visible range.
    pub highlight_rev: u64,
    pub highlight_width: f32,
    pub visible_lines: std::ops::Range<usize>,
    pub line_count: usize,
    /// Request keyboard focus on the editor on the next frame (new documents).
    pub focus_requested: bool,
    /// Last viewport rect of the scroll area (for mapping scroll offsets).
    pub viewport: Option<egui::Rect>,
    pub last_scroll_offset: f32,
    pub scroll_anchor_line: usize,
    /// Byte offset of every line start in `mirror` (cached per revision).
    pub line_starts: Vec<usize>,
    /// Syntax-highlight cache for fenced code blocks (see `rich::CodeCache`).
    pub code_cache: crate::rich::CodeCache,
    /// Per-block source styling cache (text hash keyed; see `views::source`).
    pub style_cache: crate::views::source::StyleCache,
    /// Galley from the last rendered frame, used to map byte offsets ↔ pixels
    /// for synchronized scrolling.
    pub last_galley: Option<Arc<egui::Galley>>,
    pub galley_pos: egui::Pos2,
    pub galley_rev: u64,
    /// Per-source-line heights (including wrapped rows) for the visible-window
    /// source editor, and their cumulative tops (`line_tops[i]` is the y offset
    /// of line `i`; `line_tops` has `line_heights.len() + 1` entries).
    pub line_heights: Vec<f32>,
    pub line_tops: Vec<f32>,
    /// Base unwrapped row height for the current source style and font size.
    pub row_height: f32,
    /// Inputs the line-height layout was computed for.
    pub heights_rev: u64,
    pub heights_parsed_rev: u64,
    pub heights_wrap_bits: u32,
    pub heights_size_bits: u32,
    pub heights_dark: bool,
    pub heights_style_key: u64,
    /// Cache of per-block wrapped line heights keyed by content hash + length.
    pub block_heights: crate::views::source::BlockHeightCache,
}

impl SourceState {
    fn new(text: &str, revision: u64) -> Self {
        Self {
            galley_cache: None,
            selection: None,
            mirror: text.to_string(),
            mirror_rev: revision,
            cursor: 0,
            prefer_next_row: false,
            top_byte: 0,
            top_fraction: 0.0,
            scroll_to_byte: None,
            scroll_to_line: None,
            highlight_rev: u64::MAX,
            highlight_width: 0.0,
            visible_lines: 0..0,
            line_count: text.lines().count().max(1),
            focus_requested: false,
            viewport: None,
            last_scroll_offset: 0.0,
            scroll_anchor_line: 0,
            line_starts: liltmd_core::text::line_starts(text),
            code_cache: HashMap::new(),
            style_cache: crate::views::source::StyleCache::new(),
            last_galley: None,
            galley_pos: egui::Pos2::ZERO,
            galley_rev: u64::MAX,
            line_heights: Vec::new(),
            line_tops: Vec::new(),
            row_height: 0.0,
            heights_rev: u64::MAX,
            heights_parsed_rev: u64::MAX,
            heights_wrap_bits: 0,
            heights_size_bits: 0,
            heights_dark: false,
            heights_style_key: u64::MAX,
            block_heights: HashMap::new(),
        }
    }
}

/// Preview pane state.
pub struct PreviewState {
    /// Block rectangles in scroll-content coordinates: (source start byte, rect).
    pub block_rects: Vec<(usize, egui::Rect)>,
    pub content_height: f32,
    pub scroll_to_byte: Option<usize>,
    pub viewport: Option<egui::Rect>,
    pub top_byte: usize,
    pub last_offset: egui::Vec2,
    /// Height cache for virtualized rendering: source start byte → height.
    pub height_cache: HashMap<usize, f32>,
    pub last_layout_width: f32,
    pub last_rev: u64,
    /// Layout positions of top-level blocks from the last frame:
    /// (start byte, top in content coords, height).
    pub positions: Vec<(usize, f32, f32)>,
    pub measured_rev: u64,
    /// Layout fingerprint of `height_cache` (see `rich::layout_key`).
    pub measured_key: u64,
}

impl Default for PreviewState {
    fn default() -> Self {
        Self {
            block_rects: Vec::new(),
            content_height: 0.0,
            scroll_to_byte: None,
            viewport: None,
            top_byte: 0,
            last_offset: egui::Vec2::ZERO,
            height_cache: HashMap::new(),
            last_layout_width: 0.0,
            last_rev: u64::MAX,
            positions: Vec::new(),
            measured_rev: u64::MAX,
            measured_key: u64::MAX,
        }
    }
}

/// Visual (WYSIWYG) pane state. Detailed editor types live in `views::visual`.
#[derive(Default)]
pub struct VisualState {
    pub view: crate::views::visual::VisualViewState,
}

/// An open document together with its views.
pub struct OpenDoc {
    pub doc: Document,
    pub title: String,
    pub parsed: Arc<ParsedDoc>,
    /// Only this snapshot is safe to index with byte ranges from `parsed`.
    pub parsed_text: Arc<String>,
    pub parsed_rev: u64,
    pub parse_pending: bool,
    pub parse_started: Instant,
    /// Revision most recently handed to the background parser, so repeated
    /// refresh calls while a parse is pending do not copy the document text
    /// and enqueue the same revision again.
    pub parse_requested_rev: u64,
    pub stats: DocStats,
    pub source: SourceState,
    pub visual: VisualState,
    pub preview: PreviewState,
    pub recovery_key: String,
    pub last_snapshot_ms: u64,
    pub last_snapshot_rev: u64,
    pub external: ExternalState,
    pub last_external_check_ms: u64,
    /// Set when the doc was opened from a recovery snapshot.
    pub recovered: bool,
    /// Transient load error shown in the tab/banner.
    pub error: Option<String>,
}

impl OpenDoc {
    pub fn new_untitled(text: &str) -> Self {
        let doc = if text.is_empty() {
            Document::new("")
        } else {
            Document::new_dirty(text)
        };
        Self::from_document(doc, "Untitled".to_string(), text)
    }

    pub fn from_loaded(path: &Path, loaded: files::LoadedFile) -> Self {
        let title = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled".to_string());
        let doc = Document::from_file(
            loaded.text.as_str(),
            path.to_path_buf(),
            loaded.bom,
            loaded.stamp,
        );
        Self::from_document(doc, title, &loaded.text)
    }

    /// Create a document from a recovery snapshot.
    pub fn from_recovery(snap: &RecoverySnapshot) -> Self {
        let mut doc = match &snap.path {
            Some(path) => Document::from_file(
                &snap.text,
                path.clone(),
                false,
                DiskStamp {
                    len: snap.disk_len.unwrap_or(0),
                    mtime_ms: snap.disk_mtime_ms.unwrap_or(0),
                    hash: snap.disk_hash.unwrap_or(0),
                },
            ),
            None => Document::new_dirty(&snap.text),
        };
        if snap.path.is_some() {
            // Recovered content is unsaved relative to the disk baseline.
            doc.reload_text(&snap.text, false);
            doc.mark_dirty();
        }
        let mut open = Self::from_document(doc, snap.title.clone(), &snap.text);
        open.recovered = true;
        open.external = ExternalState::Notify("Recovered unsaved changes".into());
        open
    }

    fn from_document(doc: Document, title: String, text: &str) -> Self {
        let revision = doc.revision();
        let parsed = Arc::new(parse_markdown(text));
        let stats = doc_stats(text);
        let recovery_key = recovery_key(doc.path.as_deref(), doc.id);
        Self {
            doc,
            title,
            parsed,
            parsed_text: Arc::new(text.to_owned()),
            parsed_rev: revision,
            parse_pending: false,
            parse_started: Instant::now(),
            parse_requested_rev: revision,
            stats,
            source: SourceState::new(text, revision),
            visual: VisualState::default(),
            preview: PreviewState::default(),
            recovery_key,
            last_snapshot_ms: 0,
            last_snapshot_rev: u64::MAX,
            external: ExternalState::Synced,
            last_external_check_ms: 0,
            recovered: false,
            error: None,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.doc.is_dirty()
    }

    pub fn revision(&self) -> u64 {
        self.doc.revision()
    }

    pub fn parsed_is_current(&self) -> bool {
        self.parsed_rev == self.doc.revision()
    }

    /// Display title for tabs: file name, with a marker for unsaved state.
    pub fn tab_title(&self) -> String {
        if self.is_dirty() {
            format!("{} •", self.title)
        } else {
            self.title.clone()
        }
    }

    pub fn full_path(&self) -> Option<PathBuf> {
        self.doc.path.clone()
    }

    /// Ensure `parsed`/`stats` reflect the current revision. Small documents
    /// parse synchronously; large ones are scheduled on the background worker.
    pub fn refresh_parse(&mut self, service: &ParseService) {
        let rev = self.doc.revision();
        if self.parsed_rev == rev {
            self.parse_pending = false;
            return;
        }
        if self.parse_pending && self.parse_requested_rev == rev {
            return;
        }
        let len = self.doc.len_bytes();
        if len <= SYNC_PARSE_LIMIT {
            let mut text = String::new();
            self.doc.write_to(&mut text);
            self.parsed = Arc::new(parse_markdown(&text));
            self.parsed_rev = rev;
            self.stats = doc_stats(&text);
            self.parsed_text = Arc::new(text);
            self.parse_pending = false;
            self.parse_requested_rev = rev;
        } else {
            service.request_snapshot(self.doc.id, rev, self.doc.text_snapshot());
            if !self.parse_pending {
                self.parse_started = Instant::now();
            }
            self.parse_pending = true;
            self.parse_requested_rev = rev;
        }
    }

    /// Apply a finished background parse result if it belongs to this doc.
    pub fn accept_parse(&mut self, result: ParseResult) -> bool {
        if result.doc_id != self.doc.id {
            return false;
        }
        if result.revision <= self.parsed_rev || result.revision != self.doc.revision() {
            return false;
        }
        self.parsed = result.parsed;
        self.parsed_text = result.text;
        self.parsed_rev = result.revision;
        self.stats = result.stats;
        self.parse_pending = false;
        self.parse_requested_rev = result.revision;
        true
    }

    /// Apply incremental document changes to the source mirror.
    pub fn sync_source_mirror(&mut self) {
        let rev = self.doc.revision();
        if self.source.mirror_rev == rev {
            return;
        }
        match self.doc.changes_since(self.source.mirror_rev) {
            Some(edits) => {
                for edit in edits {
                    let start = edit.start.min(self.source.mirror.len());
                    let end = edit.end.min(self.source.mirror.len());
                    if start <= end
                        && self.source.mirror.is_char_boundary(start)
                        && self.source.mirror.is_char_boundary(end)
                    {
                        self.source.mirror.replace_range(start..end, &edit.text);
                    } else {
                        let mut text = String::new();
                        self.doc.write_to(&mut text);
                        self.source.mirror = text;
                        break;
                    }
                }
                self.source.mirror_rev = rev;
            }
            None => {
                let mut text = String::new();
                self.doc.write_to(&mut text);
                self.source.mirror = text;
                self.source.mirror_rev = rev;
            }
        }
        self.refresh_source_line_index();
        crate::rich::trim_code_cache(&mut self.source.code_cache, self.parsed.blocks.len());
        let len = self.source.mirror.len();
        self.source.cursor = liltmd_core::text::floor_char_boundary(
            &self.source.mirror,
            self.source.cursor.min(len),
        );
    }

    /// Refresh the source line index, reusing the parsed document's line
    /// starts when the parse matches the mirrored text (avoids a second full
    /// scan on every edit), and otherwise scanning the mirror.
    pub fn refresh_source_line_index(&mut self) {
        if self.parsed_is_current() && self.parsed.source_len == self.source.mirror.len() {
            self.source.line_starts = self.parsed.lines.clone();
        } else {
            self.source.line_starts = liltmd_core::text::line_starts(&self.source.mirror);
        }
        self.source.line_count = self.source.line_starts.len().max(1);
    }

    /// Build a recovery snapshot for this document.
    pub fn make_snapshot(&self) -> RecoverySnapshot {
        let mut text = String::new();
        self.doc.write_to(&mut text);
        files::make_snapshot(
            self.recovery_key.clone(),
            self.doc.path.clone(),
            self.title.clone(),
            text,
            self.doc.disk.as_ref(),
            self.is_dirty(),
        )
    }

    /// Build a recovery snapshot request without materializing the document
    /// text on the caller's thread.
    pub fn make_snapshot_request(&self) -> PendingSnapshot {
        let disk = self.doc.disk.as_ref();
        PendingSnapshot {
            key: self.recovery_key.clone(),
            path: self.doc.path.clone(),
            title: self.title.clone(),
            text: self.doc.text_snapshot(),
            saved_at_ms: now_ms(),
            disk_hash: disk.map(|d| d.hash),
            disk_len: disk.map(|d| d.len),
            disk_mtime_ms: disk.map(|d| d.mtime_ms),
            dirty: self.is_dirty(),
        }
    }

    /// Save the document to its path (or `path` when provided) atomically.
    pub fn save_to(
        &mut self,
        path: &Path,
        recovery: &files::RecoveryStore,
    ) -> Result<(), liltmd_core::CoreError> {
        let mut text = String::new();
        self.doc.write_to(&mut text);
        let stamp = files::atomic_save(path, &text, self.doc.bom)?;
        self.doc.mark_saved(stamp, path.to_path_buf());
        self.title = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled".to_string());
        self.external = ExternalState::Synced;
        let _ = recovery.remove_snapshot(&self.recovery_key);
        self.last_snapshot_rev = self.doc.revision();
        Ok(())
    }

    /// Reload the document text from disk, resetting undo history.
    pub fn reload_from_disk(
        &mut self,
        service: &ParseService,
    ) -> Result<(), liltmd_core::CoreError> {
        let Some(path) = self.doc.path.clone() else {
            return Ok(());
        };
        let loaded = files::load_file(&path)?;
        self.doc.reload_text(&loaded.text, loaded.bom);
        self.doc.disk = Some(loaded.stamp);
        // Reset view mirrors so every pane rebuilds from the new content.
        self.source = SourceState::new(&loaded.text, self.doc.revision());
        self.visual.view = Default::default();
        self.preview.block_rects.clear();
        self.preview.height_cache.clear();
        self.preview.last_rev = u64::MAX;
        self.external = ExternalState::Synced;
        self.refresh_parse(service);
        Ok(())
    }

    /// Handle an external change discovered by polling.
    pub fn note_external_change(&mut self, status: files::ExternalStatus) {
        match status {
            files::ExternalStatus::Unchanged => {
                if matches!(
                    self.external,
                    ExternalState::ChangedOnDisk { .. } | ExternalState::MissingOnDisk
                ) {
                    self.external = ExternalState::Synced;
                }
            }
            files::ExternalStatus::Changed(stamp) => {
                let same_as_memory = stamp.hash == self.doc.content_hash();
                if same_as_memory {
                    self.doc.disk = Some(stamp);
                    self.external = ExternalState::Synced;
                } else if self.is_dirty() {
                    self.external = ExternalState::Conflict { stamp };
                } else {
                    self.external = ExternalState::ChangedOnDisk { stamp };
                }
            }
            files::ExternalStatus::Missing => {
                if self.doc.path.is_some() {
                    self.external = ExternalState::MissingOnDisk;
                }
            }
            files::ExternalStatus::Unreadable(_) => {}
        }
    }
}

/// Human-friendly relative time for "saved just now" style hints.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Returns true when two paths point at the same file.
pub fn paths_equal(a: &Path, b: &Path) -> bool {
    same_path(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use liltmd_core::Transaction;
    use std::time::Duration;

    fn snapshot(key: &str, text: &str) -> RecoverySnapshot {
        files::make_snapshot(key.into(), None, "Doc".into(), text.into(), None, true)
    }

    fn wait_for(store: &RecoveryStore, key: &str, expect: &str) -> bool {
        for _ in 0..300 {
            if let Some(s) = store.list_snapshots().into_iter().find(|s| s.key == key) {
                if s.text == expect {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    #[test]
    fn snapshot_service_coalesces_to_the_newest_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecoveryStore::new(dir.path().to_path_buf());
        let svc = SnapshotService::start(store.clone());
        for i in 1..=10 {
            svc.request(snapshot("doc", &format!("version {i}")));
        }
        assert!(wait_for(&store, "doc", "version 10"));
    }

    #[test]
    fn snapshot_service_drop_flushes_pending_writes() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecoveryStore::new(dir.path().to_path_buf());
        let svc = SnapshotService::start(store.clone());
        svc.request(snapshot("flush", "final text"));
        drop(svc);
        let loaded = store.list_snapshots();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].text, "final text");
    }

    #[test]
    fn cancelled_snapshot_is_not_rewritten_after_removal() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecoveryStore::new(dir.path().to_path_buf());
        let svc = SnapshotService::start(store.clone());
        svc.request(snapshot("gone", "first"));
        assert!(wait_for(&store, "gone", "first"));
        // Queue a newer snapshot, cancel it, then remove the file (what a clean
        // save does). The worker must not recreate it afterwards.
        svc.request(snapshot("gone", "second"));
        svc.cancel("gone");
        store.remove_snapshot("gone").unwrap();
        std::thread::sleep(Duration::from_millis(80));
        assert!(store.list_snapshots().is_empty());
    }

    #[test]
    fn snapshot_service_handles_multiple_documents() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecoveryStore::new(dir.path().to_path_buf());
        let svc = SnapshotService::start(store.clone());
        svc.request(snapshot("a", "alpha"));
        svc.request(snapshot("b", "beta"));
        svc.request(snapshot("a", "alpha 2"));
        assert!(wait_for(&store, "a", "alpha 2"));
        assert!(wait_for(&store, "b", "beta"));
    }

    #[test]
    fn pending_snapshot_materializes_on_worker_and_flushes_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecoveryStore::new(dir.path().to_path_buf());
        let svc = SnapshotService::start(store.clone());
        let mut open = OpenDoc::new_untitled("draft αβ\n");
        let key = open.recovery_key.clone();
        svc.request_pending(open.make_snapshot_request());
        // An edit after queuing must not change the queued snapshot's text.
        let tx = Transaction::new("edit").edit(liltmd_core::TextEdit::insert(0, "x"));
        open.doc.apply(tx).unwrap();
        drop(svc);
        let loaded = store.list_snapshots();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].key, key);
        assert_eq!(loaded[0].title, "Untitled");
        assert_eq!(loaded[0].text, "draft αβ\n");
        assert!(loaded[0].dirty);
    }

    #[test]
    fn cancelled_pending_snapshot_is_not_written() {
        let dir = tempfile::tempdir().unwrap();
        let store = RecoveryStore::new(dir.path().to_path_buf());
        let svc = SnapshotService::start(store.clone());
        let open = OpenDoc::new_untitled("draft");
        let key = open.recovery_key.clone();
        svc.request_pending(open.make_snapshot_request());
        svc.cancel(&key);
        store.remove_snapshot(&key).unwrap();
        std::thread::sleep(Duration::from_millis(80));
        assert!(store.list_snapshots().is_empty());
    }

    #[test]
    fn parse_snapshot_request_isolates_text_and_matches_full_parse() {
        let mut text = "alpha\nβeta\n".to_string();
        while text.len() < SYNC_PARSE_LIMIT + 1024 {
            text.push_str("## Section\n\nParagraph with **bold** and *italic*.\n\n");
        }
        let mut doc = Document::new(&text);
        let service = ParseService::start();
        service.request_snapshot(11, 1, doc.text_snapshot());
        // Mutating the document after requesting must not affect the snapshot
        // the worker materializes for revision 1.
        let tx = Transaction::new("edit").edit(liltmd_core::TextEdit::insert(0, "X"));
        doc.apply(tx).unwrap();
        let first = service.receive_parse();
        assert_eq!(first.revision, 1);
        assert_eq!(*first.text, text);
        assert_eq!(*first.parsed, parse_markdown(&text));
        assert_eq!(first.stats, doc_stats(&text));

        let edited = doc.text();
        service.request_snapshot(11, 2, doc.text_snapshot());
        let second = service.receive_parse();
        assert_eq!(second.revision, 2);
        assert_eq!(*second.text, edited);
        assert_eq!(*second.parsed, parse_markdown(&edited));
        assert_eq!(second.stats, doc_stats(&edited));
    }

    #[test]
    fn parse_service_incremental_revisions_match_full_parse() {
        let mut text = String::new();
        while text.len() < SYNC_PARSE_LIMIT + 1024 {
            text.push_str("## Section\n\nParagraph text with **bold** and *italic*.\n\n");
        }
        let service = ParseService::start();
        service.request(7, 1, text.clone());
        let first = service.receive_parse();
        assert_eq!(first.revision, 1);
        assert_eq!(*first.parsed, parse_markdown(&text));
        assert_eq!(first.stats, doc_stats(&text));

        let needle = "Paragraph text with";
        let at = text.find(needle).unwrap() + needle.len();
        text.insert_str(at, " edited");
        service.request(7, 2, text.clone());
        let second = service.receive_parse();
        assert_eq!(second.revision, 2);
        assert_eq!(*second.parsed, parse_markdown(&text));
        assert_eq!(second.stats, doc_stats(&text));

        text.push_str("tail");
        service.request(7, 3, text.clone());
        let third = service.receive_parse();
        assert_eq!(third.revision, 3);
        assert_eq!(*third.parsed, parse_markdown(&text));

        service.forget(7);
        let fresh = "# Replacement\n\nCompletely different text.\n";
        service.request(7, 4, fresh.to_string());
        let fourth = service.receive_parse();
        assert_eq!(fourth.revision, 4);
        assert_eq!(*fourth.parsed, parse_markdown(fresh));
    }

    #[test]
    fn external_change_uses_content_hash_without_materializing() {
        let mut open = OpenDoc::new_untitled("line1\r\nαβ\n");
        let text = open.doc.text();
        let mut stamp = DiskStamp {
            len: text.len() as u64,
            mtime_ms: 0,
            hash: liltmd_core::text::fnv1a64(text.as_bytes()),
        };
        open.note_external_change(files::ExternalStatus::Changed(stamp.clone()));
        assert_eq!(open.external, ExternalState::Synced);
        assert_eq!(open.doc.disk, Some(stamp.clone()));

        stamp.hash ^= 1;
        open.note_external_change(files::ExternalStatus::Changed(stamp.clone()));
        assert_eq!(
            open.external,
            ExternalState::Conflict {
                stamp: stamp.clone()
            }
        );

        open.doc.mark_clean();
        open.note_external_change(files::ExternalStatus::Changed(stamp.clone()));
        assert_eq!(open.external, ExternalState::ChangedOnDisk { stamp });
    }

    #[test]
    fn source_line_index_reuses_current_parse_lines() {
        let mut open = OpenDoc::new_untitled("# A\n\npara\n");
        let service = ParseService::start();
        let edit = Transaction::new("edit").edit(liltmd_core::TextEdit::insert(0, "x"));
        open.doc.apply(edit).unwrap();
        let mut text = String::new();
        open.doc.write_to(&mut text);
        open.source.mirror = text;
        open.source.mirror_rev = open.doc.revision();
        open.refresh_parse(&service);
        assert!(open.parsed_is_current());
        open.refresh_source_line_index();
        assert_eq!(open.source.line_starts, open.parsed.lines);
        assert_eq!(open.source.line_count, open.parsed.lines.len());

        // With a stale parse the index still falls back to scanning the mirror.
        let edit = Transaction::new("edit").edit(liltmd_core::TextEdit::insert(0, "y"));
        open.doc.apply(edit).unwrap();
        let mut text = String::new();
        open.doc.write_to(&mut text);
        open.source.mirror = text;
        open.source.mirror_rev = open.doc.revision();
        assert!(!open.parsed_is_current());
        open.refresh_source_line_index();
        assert_eq!(
            open.source.line_starts,
            liltmd_core::text::line_starts(&open.source.mirror)
        );
    }
}
