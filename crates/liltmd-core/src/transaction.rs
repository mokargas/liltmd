use crate::error::{CoreError, Result};
use crate::text::fnv1a64;

/// A single splice in the document text.
///
/// Replaces the bytes `start..end` with `text`. Offsets are byte offsets in
/// the UTF-8 document text.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TextEdit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

impl TextEdit {
    pub fn insert(at: usize, text: impl Into<String>) -> Self {
        Self {
            start: at,
            end: at,
            text: text.into(),
        }
    }

    pub fn delete(start: usize, end: usize) -> Self {
        Self {
            start,
            end,
            text: String::new(),
        }
    }

    pub fn replace(start: usize, end: usize, text: impl Into<String>) -> Self {
        Self {
            start,
            end,
            text: text.into(),
        }
    }

    /// Length of the inserted text in bytes.
    pub fn inserted_len(&self) -> usize {
        self.text.len()
    }

    /// Length of the replaced range in bytes.
    pub fn replaced_len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// Net byte-length change of this edit.
    pub fn delta(&self) -> isize {
        self.inserted_len() as isize - self.replaced_len() as isize
    }

    pub fn is_noop(&self) -> bool {
        self.start == self.end && self.text.is_empty()
    }

    /// Offset immediately after the inserted text in post-edit coordinates.
    pub fn after(&self) -> usize {
        self.start + self.inserted_len()
    }
}

/// An atomic, source-preserving editing transaction.
///
/// A transaction is an ordered set of non-overlapping splices expressed in
/// pre-transaction coordinates. Every mutation of a [`crate::Document`] goes
/// through a transaction, which is what makes shared undo/redo and precise
/// preservation of untouched Markdown possible.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Transaction {
    /// Human-readable label, shown in undo tooltips/history.
    pub label: String,
    /// Splices in pre-transaction coordinates, sorted and non-overlapping.
    pub edits: Vec<TextEdit>,
    /// Optional coalescing key: consecutive transactions with the same key
    /// (e.g. single-character typing) merge into one undo step.
    pub merge_key: Option<String>,
}

impl Transaction {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            edits: Vec::new(),
            merge_key: None,
        }
    }

    pub fn replace(
        label: impl Into<String>,
        start: usize,
        end: usize,
        text: impl Into<String>,
    ) -> Self {
        Self::new(label).edit(TextEdit::replace(start, end, text))
    }

    pub fn insert(label: impl Into<String>, at: usize, text: impl Into<String>) -> Self {
        Self::new(label).edit(TextEdit::insert(at, text))
    }

    pub fn delete(label: impl Into<String>, start: usize, end: usize) -> Self {
        Self::new(label).edit(TextEdit::delete(start, end))
    }

    pub fn edit(mut self, edit: TextEdit) -> Self {
        if !edit.is_noop() {
            self.edits.push(edit);
        }
        self
    }

    pub fn edits(mut self, edits: impl IntoIterator<Item = TextEdit>) -> Self {
        self.edits
            .extend(edits.into_iter().filter(|e| !e.is_noop()));
        self
    }

    pub fn merge_key(mut self, key: impl Into<String>) -> Self {
        self.merge_key = Some(key.into());
        self
    }

    pub fn is_empty(&self) -> bool {
        self.edits.iter().all(TextEdit::is_noop)
    }

    /// Sort edits and validate that they are in bounds and non-overlapping.
    /// Character-boundary validation is performed by the document against its
    /// rope (see [`crate::Document::apply`]).
    pub fn normalize(&mut self, len: usize) -> Result<()> {
        self.edits.retain(|e| !e.is_noop());
        self.edits.sort_by_key(|e| (e.start, e.end));
        let mut prev_end = 0usize;
        for edit in &self.edits {
            if edit.start > edit.end || edit.end > len {
                return Err(CoreError::OutOfBounds {
                    start: edit.start,
                    end: edit.end,
                    len,
                });
            }
            if edit.start < prev_end {
                return Err(CoreError::OverlappingEdits {
                    first: prev_end,
                    second: edit.start,
                });
            }
            prev_end = edit.end;
        }
        Ok(())
    }

    /// Apply this transaction's edits to a plain string, returning the new
    /// string. Edits are sorted by position first. Used by views that mirror
    /// the document text and by tests.
    pub fn apply_to_string(&self, text: &str) -> String {
        let mut edits: Vec<&TextEdit> = self.edits.iter().collect();
        edits.sort_by_key(|e| (e.start, e.end));
        let mut out = String::with_capacity(text.len());
        let mut cursor = 0usize;
        for edit in edits {
            let start = edit.start.min(text.len());
            let end = edit.end.min(text.len());
            if start < cursor || end < start {
                continue;
            }
            out.push_str(&text[cursor..start]);
            out.push_str(&edit.text);
            cursor = end;
        }
        out.push_str(&text[cursor..]);
        out
    }

    /// Apply an ordered list of edits sequentially to a plain string. Each
    /// edit is expressed in the coordinates produced by all previous edits,
    /// which is how revision-log entries are replayed.
    pub fn apply_edits_to_string(text: &str, edits: &[TextEdit]) -> String {
        let mut out = text.to_string();
        for edit in edits {
            let start = edit.start.min(out.len());
            let end = edit.end.min(out.len());
            if start <= end {
                out.replace_range(start..end, &edit.text);
            }
        }
        out
    }

    /// Combine consecutive per-view edits into a single replacement between
    /// `old` and `new` over their common span. Returns `None` when the texts
    /// are identical.
    ///
    /// This is used by the source editor to turn an egui `TextEdit` buffer
    /// change into the smallest possible transaction.
    pub fn minimal_diff(old: &str, new: &str) -> Option<TextEdit> {
        if old == new {
            return None;
        }
        let old_b = old.as_bytes();
        let new_b = new.as_bytes();
        let mut prefix = 0usize;
        let max_prefix = old_b.len().min(new_b.len());
        while prefix < max_prefix && old_b[prefix] == new_b[prefix] {
            prefix += 1;
        }
        // Never split a UTF-8 sequence.
        while prefix > 0 && (!old.is_char_boundary(prefix) || !new.is_char_boundary(prefix)) {
            prefix -= 1;
        }
        let mut suffix = 0usize;
        let max_suffix = (old_b.len() - prefix).min(new_b.len() - prefix);
        while suffix < max_suffix
            && old_b[old_b.len() - 1 - suffix] == new_b[new_b.len() - 1 - suffix]
        {
            suffix += 1;
        }
        while suffix > 0
            && (!old.is_char_boundary(old.len() - suffix)
                || !new.is_char_boundary(new.len() - suffix))
        {
            suffix -= 1;
        }
        let old_end = old.len() - suffix;
        let new_end = new.len() - suffix;
        Some(TextEdit {
            start: prefix,
            end: old_end,
            text: new[prefix..new_end].to_string(),
        })
    }

    /// Fingerprint of the transaction content (used for stale-task checks).
    pub fn fingerprint(&self) -> u64 {
        let mut buf = String::new();
        for e in &self.edits {
            buf.push_str(&format!("{}:{}:{};", e.start, e.end, e.text.len()));
            buf.push_str(&e.text);
        }
        fnv1a64(buf.as_bytes())
    }
}

/// An applied transaction together with its inverse, stored on the undo stack
/// and in the revision log.
#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub label: String,
    pub merge_key: Option<String>,
    /// Edits in the coordinates *before* the transaction.
    pub forward: Vec<TextEdit>,
    /// Edits in the coordinates *after* the transaction that undo `forward`.
    pub inverse: Vec<TextEdit>,
    /// Revision produced by this transaction.
    pub revision: u64,
    /// Monotonic timestamp (milliseconds) for coalescing.
    pub time_ms: u64,
}

impl HistoryEntry {
    /// Compute the inverse edits for `forward` applied to `before`.
    pub fn inverse_for(before: &str, forward: &[TextEdit]) -> Vec<TextEdit> {
        let mut inverse = Vec::with_capacity(forward.len());
        let mut shift: isize = 0;
        for edit in forward {
            let new_start = (edit.start as isize + shift) as usize;
            let new_end = new_start + edit.inserted_len();
            let original = before[edit.start..edit.end].to_string();
            inverse.push(TextEdit {
                start: new_start,
                end: new_end,
                text: original,
            });
            shift += edit.delta();
        }
        inverse
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_diff_finds_single_splice() {
        let edit = Transaction::minimal_diff("hello world", "hello brave world").unwrap();
        assert_eq!(edit, TextEdit::insert(6, "brave "));
        let edit = Transaction::minimal_diff("hello brave world", "hello world").unwrap();
        assert_eq!(edit, TextEdit::delete(6, 12));
        assert!(Transaction::minimal_diff("same", "same").is_none());
    }

    #[test]
    fn minimal_diff_respects_utf8_boundaries() {
        let edit = Transaction::minimal_diff("aé😀b", "aé😀xb").unwrap();
        assert_eq!(edit, TextEdit::insert(7, "x"));
        let edit = Transaction::minimal_diff("héllo", "hallo").unwrap();
        assert_eq!(edit, TextEdit::replace(1, 3, "a"));
    }

    #[test]
    fn inverse_round_trips() {
        let before = "alpha\nbeta\ngamma\n";
        let forward = vec![
            TextEdit::replace(0, 5, "ALPHA!"),
            TextEdit::delete(11, 15),
            TextEdit::insert(16, "GAMMA"),
        ];
        let after = Transaction {
            label: "forward".into(),
            edits: forward.clone(),
            merge_key: None,
        }
        .apply_to_string(before);
        let inverse = HistoryEntry::inverse_for(before, &forward);
        // Inverse edits are all expressed in post-transaction coordinates and
        // must be replayed from the end of the document towards the start.
        let mut restored = after.clone();
        for edit in inverse.iter().rev() {
            restored.replace_range(edit.start..edit.end, &edit.text);
        }
        assert_eq!(restored, before);
    }

    #[test]
    fn apply_to_string_handles_multiple_edits() {
        let tx = Transaction::new("multi")
            .edit(TextEdit::replace(0, 3, "one"))
            .edit(TextEdit::delete(4, 7))
            .edit(TextEdit::insert(11, "!"));
        let out = tx.apply_to_string("abc def ghi");
        assert_eq!(out, "one  ghi!");
    }
}
