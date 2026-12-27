use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ropey::Rope;

use crate::error::{CoreError, Result};
use crate::text::{clamp_offset, detect_eol, fnv1a64};
use crate::transaction::{HistoryEntry, TextEdit, Transaction};

/// Maximum number of entries kept in the catch-up log used by views to apply
/// incremental edits. Views older than this rebuild from the rope.
const LOG_CAPACITY: usize = 512;
/// Coalescing window for typing/backspace undo steps.
const MERGE_WINDOW: Duration = Duration::from_millis(1200);

/// Information about the on-disk version a document was last synced with.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DiskStamp {
    /// File length in bytes.
    pub len: u64,
    /// Last modification time in milliseconds since the Unix epoch.
    pub mtime_ms: u64,
    /// FNV-1a hash of the file bytes.
    pub hash: u64,
}

impl DiskStamp {
    pub fn from_bytes(bytes: &[u8], mtime: Option<SystemTime>) -> Self {
        let mtime_ms = mtime
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Self {
            len: bytes.len() as u64,
            mtime_ms,
            hash: fnv1a64(bytes),
        }
    }
}

/// One entry of the revision log that lets views apply only the edits they
/// have not seen yet.
#[derive(Debug, Clone)]
struct LogEntry {
    revision: u64,
    edits: Vec<TextEdit>,
}

/// The authoritative, source-preserving document buffer.
///
/// `Document` stores the exact Markdown text in a Rope, never re-serializes
/// anything, and only mutates text through validated [`Transaction`]s. It is
/// completely independent of egui so it can be tested headlessly and reused
/// from other front ends.
#[derive(Debug, Clone)]
pub struct Document {
    rope: Rope,
    revision: u64,
    saved_revision: Option<u64>,
    undo_stack: Vec<HistoryEntry>,
    redo_stack: Vec<HistoryEntry>,
    log: VecDeque<LogEntry>,
    /// Monotonic logical clock used for merge windows (also testable).
    clock_ms: u64,
    /// Preferred line ending detected at load time.
    eol: &'static str,
    /// Whether the file started with a UTF-8 byte order mark.
    pub bom: bool,
    /// Path on disk, when the document has been saved or opened.
    pub path: Option<PathBuf>,
    /// Stamp of the last version read from or written to disk.
    pub disk: Option<DiskStamp>,
    /// Stable identifier used for recovery snapshots and view keys.
    pub id: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self::new("")
    }
}

/// Cheap, isolated view of the document text for background work.
///
/// Cloning a `TextSnapshot` shares the rope's copy-on-write nodes, so handing
/// text to a worker does not copy the document on the caller's thread.
/// Materialize it on the worker with [`TextSnapshot::write_to`] or
/// [`TextSnapshot::into_text`].
#[derive(Clone)]
pub struct TextSnapshot {
    rope: Rope,
}

impl TextSnapshot {
    pub fn from_text(text: &str) -> Self {
        Self {
            rope: Rope::from_str(text),
        }
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    /// Append the full snapshot text into existing storage without a new
    /// allocation when capacity allows.
    pub fn write_to(&self, out: &mut String) {
        out.clear();
        out.reserve(self.rope.len_bytes());
        for chunk in self.rope.chunks() {
            out.push_str(chunk);
        }
    }

    pub fn into_text(self) -> String {
        let mut out = String::new();
        self.write_to(&mut out);
        out
    }

    pub fn hash(&self) -> u64 {
        hash_rope(&self.rope)
    }
}

fn hash_rope(rope: &Rope) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for chunk in rope.chunks() {
        for &b in chunk.as_bytes() {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

impl Document {
    pub fn new(text: &str) -> Self {
        let rope = Rope::from_str(text);
        let eol = detect_eol(text);
        Self {
            rope,
            revision: 0,
            saved_revision: Some(0),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            log: VecDeque::new(),
            clock_ms: 0,
            eol,
            bom: false,
            path: None,
            disk: None,
            id: next_doc_id(),
        }
    }

    /// Create a document that is considered dirty from the start (e.g. an
    /// unsaved scratch document with preset text).
    pub fn new_dirty(text: &str) -> Self {
        let mut doc = Self::new(text);
        doc.saved_revision = None;
        doc
    }

    /// Create a document associated with a path and on-disk stamp.
    pub fn from_file(text: &str, path: PathBuf, bom: bool, disk: DiskStamp) -> Self {
        let mut doc = Self::new(text);
        doc.path = Some(path);
        doc.bom = bom;
        doc.disk = Some(disk);
        doc
    }

    pub fn len_bytes(&self) -> usize {
        self.rope.len_bytes()
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn is_empty(&self) -> bool {
        self.rope.len_bytes() == 0
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Revision at which the document was last saved or loaded.
    pub fn saved_revision(&self) -> Option<u64> {
        self.saved_revision
    }

    /// True when there are unsaved changes.
    pub fn is_dirty(&self) -> bool {
        self.saved_revision != Some(self.revision)
    }

    pub fn eol(&self) -> &'static str {
        self.eol
    }

    pub fn line_count(&self) -> usize {
        self.rope.len_lines()
    }

    /// Full text as a `String` (O(n) copy; views cache their own mirrors).
    pub fn text(&self) -> String {
        self.rope.to_string()
    }

    /// Append the full text into an existing buffer without allocating a new
    /// `String` (still O(n), used by background parsers).
    pub fn write_to(&self, out: &mut String) {
        out.clear();
        out.reserve(self.rope.len_bytes());
        for chunk in self.rope.chunks() {
            out.push_str(chunk);
        }
    }

    /// Cheap snapshot for background workers; does not copy the text.
    pub fn text_snapshot(&self) -> TextSnapshot {
        TextSnapshot {
            rope: self.rope.clone(),
        }
    }

    /// FNV-1a hash of the document bytes without materializing the text.
    pub fn content_hash(&self) -> u64 {
        hash_rope(&self.rope)
    }

    pub fn slice(&self, start: usize, end: usize) -> String {
        let text = self.text();
        let s = clamp_offset(&text, start);
        let e = clamp_offset(&text, end);
        if s <= e {
            text[s..e].to_string()
        } else {
            String::new()
        }
    }

    /// Text of a 0-based line without its line terminator.
    pub fn line(&self, line: usize) -> String {
        if line >= self.rope.len_lines() {
            return String::new();
        }
        let slice = self.rope.line(line);
        slice.to_string().trim_end_matches(['\r', '\n']).to_string()
    }

    /// Byte offset at which a 0-based line starts.
    pub fn line_start_byte(&self, line: usize) -> usize {
        self.rope
            .line_to_byte(line.min(self.rope.len_lines().saturating_sub(1)))
    }

    /// 0-based line index containing a byte offset.
    pub fn line_of_byte(&self, byte: usize) -> usize {
        let char_idx = self.rope.byte_to_char(byte.min(self.len_bytes()));
        self.rope.char_to_line(char_idx)
    }

    /// Read the text of a range without copying the whole document.
    pub fn slice_fast(&self, start: usize, end: usize) -> String {
        let len = self.len_bytes();
        let start = start.min(len);
        let end = end.min(len);
        if start >= end {
            return String::new();
        }
        let c0 = self.rope.byte_to_char(start);
        let c1 = self.rope.byte_to_char(end);
        self.rope.slice(c0..c1).to_string()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo_stack.last().map(|e| e.label.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo_stack.last().map(|e| e.label.as_str())
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Apply a transaction atomically. On error nothing is modified.
    pub fn apply(&mut self, mut tx: Transaction) -> Result<u64> {
        let len = self.len_bytes();
        tx.normalize(len)?;
        self.validate_char_boundaries(&tx)?;
        if tx.edits.is_empty() {
            return Ok(self.revision);
        }
        let inverse = self.inverse_for(&tx.edits);

        // Apply from the end so earlier offsets stay valid.
        for edit in tx.edits.iter().rev() {
            let c0 = self.rope.byte_to_char(edit.start);
            let c1 = self.rope.byte_to_char(edit.end);
            if c1 > c0 {
                self.rope.remove(c0..c1);
            }
            if !edit.text.is_empty() {
                self.rope.insert(c0, &edit.text);
            }
        }

        self.clock_ms = self.clock_ms.saturating_add(1);
        self.revision += 1;
        self.redo_stack.clear();

        let entry = HistoryEntry {
            label: tx.label.clone(),
            merge_key: tx.merge_key.clone(),
            forward: tx.edits.clone(),
            inverse,
            revision: self.revision,
            time_ms: self.clock_ms,
        };

        let merged = self.try_merge_with_top(&entry);
        if !merged {
            self.undo_stack.push(entry);
            if self.undo_stack.len() > 10_000 {
                self.undo_stack.remove(0);
            }
        }

        self.log.push_back(LogEntry {
            revision: self.revision,
            edits: tx.edits,
        });
        while self.log.len() > LOG_CAPACITY {
            self.log.pop_front();
        }

        Ok(self.revision)
    }

    /// Compute inverse edits directly from the pre-edit rope. Only the
    /// replaced ranges are copied, not the whole document.
    fn inverse_for(&self, forward: &[TextEdit]) -> Vec<TextEdit> {
        let mut inverse = Vec::with_capacity(forward.len());
        let mut shift: isize = 0;
        for edit in forward {
            let new_start = (edit.start as isize + shift) as usize;
            let new_end = new_start + edit.inserted_len();
            let c0 = self.rope.byte_to_char(edit.start);
            let c1 = self.rope.byte_to_char(edit.end);
            let original = self.rope.slice(c0..c1).to_string();
            inverse.push(TextEdit {
                start: new_start,
                end: new_end,
                text: original,
            });
            shift += edit.delta();
        }
        inverse
    }

    /// Validate that every edit offset lies on a UTF-8 character boundary
    /// without copying the document text.
    fn validate_char_boundaries(&self, tx: &Transaction) -> Result<()> {
        for edit in &tx.edits {
            let c0 = self.rope.byte_to_char(edit.start);
            let c1 = self.rope.byte_to_char(edit.end);
            // byte_to_char rounds down; if the byte offset is not a boundary,
            // char_to_byte(c0) != edit.start.
            if self.rope.char_to_byte(c0) != edit.start || self.rope.char_to_byte(c1) != edit.end {
                return Err(CoreError::NotCharBoundary {
                    start: edit.start,
                    end: edit.end,
                });
            }
        }
        Ok(())
    }

    /// Attempt to coalesce single-character typing/deleting into the top undo
    /// entry. Returns true when merged.
    fn try_merge_with_top(&mut self, entry: &HistoryEntry) -> bool {
        let merge_ticks = MERGE_WINDOW.as_millis() as u64;
        let Some(top) = self.undo_stack.last_mut() else {
            return false;
        };
        let Some(key) = entry.merge_key.as_deref() else {
            return false;
        };
        if top.merge_key.as_deref() != Some(key) {
            return false;
        }
        if entry.time_ms.saturating_sub(top.time_ms) > merge_ticks {
            return false;
        }
        if top.forward.len() != 1 || entry.forward.len() != 1 || top.inverse.len() != 1 {
            return false;
        }
        let prev_f = top.forward[0].clone();
        let new_f = &entry.forward[0];
        let prev_i = top.inverse[0].clone();
        let new_i = &entry.inverse[0];
        match key {
            "typing" => {
                // Pure insertions at the same logical position extending forward.
                if prev_f.start == prev_f.end
                    && new_f.start == new_f.end
                    && new_f.start == prev_f.after()
                    && new_i.start == new_f.start
                    && new_i.text.is_empty()
                {
                    let merged_len = prev_f.inserted_len() + new_f.inserted_len();
                    top.forward[0].text = format!("{}{}", prev_f.text, new_f.text);
                    top.inverse[0].text = format!("{}{}", prev_i.text, new_i.text);
                    top.inverse[0].end = top.inverse[0].start + merged_len;
                    top.revision = entry.revision;
                    top.time_ms = entry.time_ms;
                    return true;
                }
                false
            }
            "backspace" | "delete" => {
                // Pure deletions of single chars adjacent to the previous one.
                if prev_f.text.is_empty() && new_f.text.is_empty() {
                    if new_f.end == prev_f.start {
                        // Extends to the left: delete [new.start, prev.end).
                        top.forward[0].start = new_f.start;
                        top.inverse[0].start = new_f.start;
                        top.inverse[0].end = new_f.start;
                        top.inverse[0].text = format!("{}{}", new_i.text, prev_i.text);
                        top.revision = entry.revision;
                        top.time_ms = entry.time_ms;
                        return true;
                    } else if new_f.start == prev_f.end {
                        // Extends to the right: delete [prev.start, new.end).
                        top.forward[0].end = new_f.end;
                        top.inverse[0].end = top.inverse[0].start;
                        top.inverse[0].text = format!("{}{}", prev_i.text, new_i.text);
                        top.revision = entry.revision;
                        top.time_ms = entry.time_ms;
                        return true;
                    }
                }
                false
            }
            _ => false,
        }
    }

    /// Undo the last transaction. Returns the label of the undone step.
    pub fn undo(&mut self) -> Option<String> {
        let entry = self.undo_stack.pop()?;
        self.replay(&entry.inverse);
        let label = entry.label.clone();
        self.redo_stack.push(entry);
        Some(label)
    }

    /// Redo the last undone transaction. Returns the label of the step.
    pub fn redo(&mut self) -> Option<String> {
        let entry = self.redo_stack.pop()?;
        self.replay(&entry.forward);
        let label = entry.label.clone();
        self.undo_stack.push(entry);
        Some(label)
    }

    fn replay(&mut self, edits: &[TextEdit]) {
        for edit in edits.iter().rev() {
            let c0 = self.rope.byte_to_char(edit.start);
            let c1 = self.rope.byte_to_char(edit.end);
            if c1 > c0 {
                self.rope.remove(c0..c1);
            }
            if !edit.text.is_empty() {
                self.rope.insert(c0, &edit.text);
            }
        }
        self.revision += 1;
        self.log.push_back(LogEntry {
            revision: self.revision,
            edits: edits.to_vec(),
        });
        while self.log.len() > LOG_CAPACITY {
            self.log.pop_front();
        }
    }

    /// Edits that happened after `from_revision`, in order. Returns `None`
    /// when the view is too far behind and must rebuild from the rope.
    pub fn changes_since(&self, from_revision: u64) -> Option<Vec<TextEdit>> {
        if from_revision == self.revision {
            return Some(Vec::new());
        }
        if from_revision > self.revision {
            return None;
        }
        let oldest = self
            .log
            .front()
            .map(|e| e.revision.saturating_sub(1))
            .unwrap_or(self.revision);
        if from_revision < oldest {
            return None;
        }
        let mut out = Vec::new();
        for entry in &self.log {
            if entry.revision > from_revision {
                out.extend(entry.edits.iter().cloned());
            }
        }
        Some(out)
    }

    /// Mark the current revision as saved (after a successful write).
    pub fn mark_saved(&mut self, stamp: DiskStamp, path: PathBuf) {
        self.saved_revision = Some(self.revision);
        self.disk = Some(stamp);
        self.path = Some(path);
    }

    /// Mark the document as having unsaved changes (used when restoring a
    /// recovery snapshot).
    pub fn mark_dirty(&mut self) {
        self.saved_revision = None;
    }

    /// Mark the document as having no unsaved changes at its current revision
    /// (used when recovery restores a clean state).
    pub fn mark_clean(&mut self) {
        self.saved_revision = Some(self.revision);
    }

    /// Replace the entire content (e.g. after an external reload) and reset
    /// the undo history. This is an explicit, non-silent operation.
    pub fn reload_text(&mut self, text: &str, bom: bool) {
        self.rope = Rope::from_str(text);
        self.eol = detect_eol(text);
        self.bom = bom;
        self.revision += 1;
        self.saved_revision = Some(self.revision);
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.log.clear();
    }

    /// Discard the redo stack (no-op helper for future use).
    pub fn clear_redo(&mut self) {
        self.redo_stack.clear();
    }

    /// Test helper: advance the logical clock so merge windows expire.
    #[doc(hidden)]
    pub fn advance_clock(&mut self, ticks: u64) {
        self.clock_ms = self.clock_ms.saturating_add(ticks);
    }
}

fn next_doc_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_str(doc: &mut Document, label: &str, start: usize, end: usize, text: &str) {
        doc.apply(Transaction::replace(label, start, end, text))
            .unwrap();
    }

    #[test]
    fn apply_preserves_untouched_text_exactly() {
        let original = "# Title\r\n\r\nSome *text* with trailing spaces   \r\n\r\n- [ ] task\r\n";
        let mut doc = Document::new(original);
        let start = original.find("*text*").unwrap();
        apply_str(&mut doc, "Bold", start, start + 6, "**text**");
        let expected = original.replace("*text*", "**text**");
        assert_eq!(doc.text(), expected);
        assert!(doc.is_dirty());
        assert_eq!(doc.revision(), 1);
    }

    #[test]
    fn undo_redo_round_trip() {
        let mut doc = Document::new("hello");
        apply_str(&mut doc, "Insert", 5, 5, " world");
        apply_str(&mut doc, "Replace", 0, 5, "goodbye");
        assert_eq!(doc.text(), "goodbye world");
        assert_eq!(doc.undo().as_deref(), Some("Replace"));
        assert_eq!(doc.text(), "hello world");
        assert_eq!(doc.undo().as_deref(), Some("Insert"));
        assert_eq!(doc.text(), "hello");
        assert!(!doc.can_undo());
        assert_eq!(doc.redo().as_deref(), Some("Insert"));
        assert_eq!(doc.text(), "hello world");
        assert_eq!(doc.redo().as_deref(), Some("Replace"));
        assert_eq!(doc.text(), "goodbye world");
        assert!(!doc.can_redo());
    }

    #[test]
    fn new_edit_clears_redo() {
        let mut doc = Document::new("a");
        apply_str(&mut doc, "one", 1, 1, "b");
        doc.undo();
        assert!(doc.can_redo());
        apply_str(&mut doc, "two", 1, 1, "c");
        assert!(!doc.can_redo());
        assert_eq!(doc.text(), "ac");
    }

    #[test]
    fn transaction_is_atomic_on_error() {
        let mut doc = Document::new("short");
        let tx = Transaction::new("bad")
            .edit(TextEdit::insert(0, "ok"))
            .edit(TextEdit::replace(2, 999, "boom"));
        assert!(doc.apply(tx).is_err());
        assert_eq!(doc.text(), "short");
        assert_eq!(doc.revision(), 0);
        assert!(!doc.can_undo());
    }

    #[test]
    fn rejects_overlapping_and_non_boundary_edits() {
        let mut doc = Document::new("aé😀b");
        let overlap = Transaction::new("x")
            .edit(TextEdit::replace(0, 3, "X"))
            .edit(TextEdit::replace(2, 3, "Y"));
        assert!(doc.apply(overlap).is_err());
        // byte 2 is inside 'é'
        let bad_boundary = Transaction::new("x").edit(TextEdit::replace(1, 2, "Y"));
        assert!(matches!(
            doc.apply(bad_boundary),
            Err(CoreError::NotCharBoundary { .. })
        ));
        assert_eq!(doc.text(), "aé😀b");
    }

    #[test]
    fn unicode_offsets_are_bytes() {
        let mut doc = Document::new("héllo 😀 wörld");
        let idx = doc.text().find("wörld").unwrap();
        apply_str(&mut doc, "Replace", idx, idx + "wörld".len(), "world");
        assert_eq!(doc.text(), "héllo 😀 world");
        doc.undo();
        assert_eq!(doc.text(), "héllo 😀 wörld");
    }

    #[test]
    fn typing_coalesces_into_one_undo_step() {
        let mut doc = Document::new("");
        for (i, ch) in "abc".chars().enumerate() {
            let tx = Transaction::insert("Typing", i, ch.to_string()).merge_key("typing");
            doc.apply(tx).unwrap();
        }
        assert_eq!(doc.text(), "abc");
        doc.undo().unwrap();
        assert_eq!(doc.text(), "");
        doc.redo().unwrap();
        assert_eq!(doc.text(), "abc");
    }

    #[test]
    fn backspace_coalesces() {
        let mut doc = Document::new("abcd");
        doc.apply(Transaction::delete("Backspace", 3, 4).merge_key("backspace"))
            .unwrap();
        doc.apply(Transaction::delete("Backspace", 2, 3).merge_key("backspace"))
            .unwrap();
        assert_eq!(doc.text(), "ab");
        doc.undo().unwrap();
        assert_eq!(doc.text(), "abcd");
    }

    #[test]
    fn merge_window_expires() {
        let mut doc = Document::new("");
        doc.apply(Transaction::insert("Typing", 0, "a").merge_key("typing"))
            .unwrap();
        doc.advance_clock(5000);
        doc.apply(Transaction::insert("Typing", 1, "b").merge_key("typing"))
            .unwrap();
        assert_eq!(doc.text(), "ab");
        doc.undo().unwrap();
        assert_eq!(doc.text(), "a");
    }

    #[test]
    fn changes_since_returns_incremental_edits() {
        let mut doc = Document::new("abc");
        let r0 = doc.revision();
        apply_str(&mut doc, "a", 3, 3, "d");
        let r1 = doc.revision();
        apply_str(&mut doc, "b", 0, 1, "A");
        let changes = doc.changes_since(r0).unwrap();
        let rebuilt = Transaction::apply_edits_to_string("abc", &changes);
        assert_eq!(rebuilt, doc.text());
        let changes = doc.changes_since(r1).unwrap();
        assert_eq!(
            Transaction::apply_edits_to_string("abcd", &changes),
            doc.text()
        );
        assert!(doc.changes_since(doc.revision()).unwrap().is_empty());
    }

    #[test]
    fn multi_edit_transaction_undo() {
        let mut doc = Document::new("one\ntwo\nthree");
        let tx = Transaction::new("Move")
            .edit(TextEdit::delete(0, 4))
            .edit(TextEdit::insert(13, "\none"));
        doc.apply(tx).unwrap();
        assert_eq!(doc.text(), "two\nthree\none");
        doc.undo();
        assert_eq!(doc.text(), "one\ntwo\nthree");
    }

    #[test]
    fn line_helpers() {
        let doc = Document::new("first\r\nsecond\nthird");
        assert_eq!(doc.line_count(), 3);
        assert_eq!(doc.line(0), "first");
        assert_eq!(doc.line(1), "second");
        assert_eq!(doc.line(2), "third");
        assert_eq!(doc.line_start_byte(1), 7);
        assert_eq!(doc.line_of_byte(8), 1);
    }

    #[test]
    fn text_snapshot_is_isolated_from_later_edits() {
        let mut doc = Document::new("alpha\nβeta\n");
        let original = doc.text();
        let snapshot = doc.text_snapshot();
        assert_eq!(snapshot.len_bytes(), doc.len_bytes());
        assert_eq!(snapshot.hash(), fnv1a64(original.as_bytes()));
        assert_eq!(doc.content_hash(), fnv1a64(original.as_bytes()));

        apply_str(&mut doc, "insert", 5, 5, "!");
        let edited = doc.text();
        assert_eq!(snapshot.into_text(), original);
        assert_eq!(doc.content_hash(), fnv1a64(edited.as_bytes()));
        assert_eq!(doc.text_snapshot().into_text(), edited);
    }

    #[test]
    fn inverse_for_matches_history_helper() {
        let before = "αβγ\nsecond line 😀\nthird\n";
        let second = before.find("second line").unwrap();
        let edits = vec![
            TextEdit::replace(0, "α".len(), "A"),
            TextEdit::delete(second, second + "second".len()),
            TextEdit::insert(before.len(), "tail"),
        ];
        let doc = Document::new(before);
        assert_eq!(
            doc.inverse_for(&edits),
            HistoryEntry::inverse_for(before, &edits)
        );
    }
}
