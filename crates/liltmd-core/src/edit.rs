//! Targeted, source-preserving editing operations on top of the block model.
//!
//! Every function is pure: it inspects the original text and its parsed block
//! model and returns a [`Transaction`] that splices only the bytes that must
//! change. Untouched Markdown is preserved byte-for-byte.

use std::ops::Range;

use crate::inline::{parse_inlines, toggle_inline_marker, InlineKind, InlineSpan};
use crate::markdown::{
    Alignment, Block, BlockKind, ListBlock, ListItem, ParsedDoc, TableBlock, TableRow,
};
use crate::transaction::{TextEdit, Transaction};

/// Kinds a block can be converted into via the block menu / slash menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockPrefix {
    Paragraph,
    Bullet,
    Ordered,
    Task,
    Quote,
}

/// Toggle an inline symmetric marker (e.g. `**` for bold, `*` for italic,
/// `~~` for strikethrough, `` ` `` for code) around `range`.
pub fn toggle_inline(text: &str, range: &Range<usize>, marker: &str) -> Option<Transaction> {
    let (start, end, new_text) = toggle_inline_marker(text, range, marker)?;
    Some(Transaction::replace(
        format!("Toggle {marker}"),
        start,
        end,
        new_text,
    ))
}

/// Wrap `range` in a link: `[selected](url)` or `[text](url)` when empty.
pub fn insert_link(
    text: &str,
    range: &Range<usize>,
    url: &str,
    title: Option<&str>,
) -> Option<Transaction> {
    let start = range.start.min(text.len());
    let end = range.end.min(text.len());
    if start > end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return None;
    }
    let label = if start == end {
        "link"
    } else {
        &text[start..end]
    };
    let title_part = match title {
        Some(t) if !t.is_empty() => format!(" \"{}\"", t.replace('"', "\\\"")),
        _ => String::new(),
    };
    let replacement = format!("[{label}]({url}{title_part})");
    Some(Transaction::replace("Insert link", start, end, replacement))
}

/// Wrap `range` as an image `![alt](url)`.
pub fn insert_image(text: &str, range: &Range<usize>, url: &str, alt: &str) -> Option<Transaction> {
    let start = range.start.min(text.len());
    let end = range.end.min(text.len());
    let alt = if !alt.is_empty() {
        alt.to_string()
    } else if end > start {
        text[start..end].to_string()
    } else {
        "image".to_string()
    };
    Some(Transaction::replace(
        "Insert image",
        start,
        end,
        format!("![{alt}]({url})"),
    ))
}

/// Change a block's heading level (`None` converts it to a paragraph).
pub fn set_heading_level(
    text: &str,
    parsed: &ParsedDoc,
    block_index: usize,
    level: Option<u8>,
) -> Option<Transaction> {
    let block = parsed.blocks.get(block_index)?;
    let level = level.map(|l| l.clamp(1, 6));
    match &block.kind {
        BlockKind::Heading {
            setext: false,
            marker,
            closing,
            ..
        } => {
            let prefix = level
                .map(|l| format!("{} ", "#".repeat(l as usize)))
                .unwrap_or_default();
            let mut tx =
                Transaction::replace("Change heading level", marker.start, marker.end, prefix);
            if let (None, Some(closing)) = (level, closing) {
                // Removing the closing hashes together with the space before them.
                let mut start = closing.start;
                while start > marker.end && matches!(text.as_bytes()[start - 1], b' ' | b'\t') {
                    start -= 1;
                }
                tx = tx.edit(TextEdit::delete(start, closing.end));
            }
            Some(tx)
        }
        BlockKind::Heading {
            setext: true,
            content,
            ..
        } => {
            let body = &text[content.clone()];
            let replacement = match level {
                Some(l) => format!("{} {}", "#".repeat(l as usize), body),
                None => body.to_string(),
            };
            Some(Transaction::replace(
                "Change heading level",
                block.range.start,
                block.range.end,
                replacement,
            ))
        }
        BlockKind::Paragraph { .. } => {
            let level = level?;
            Some(Transaction::insert(
                "Change heading level",
                block.range.start,
                format!("{} ", "#".repeat(level as usize)),
            ))
        }
        _ => None,
    }
}

fn leading_whitespace(s: &str) -> &str {
    let idx = s
        .char_indices()
        .find(|(_, c)| !matches!(c, ' ' | '\t'))
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    &s[..idx]
}

/// Convert a block into another block kind by adding/replacing/removing
/// prefixes while keeping its content text intact.
pub fn set_block_prefix(
    text: &str,
    parsed: &ParsedDoc,
    block_index: usize,
    target: BlockPrefix,
) -> Option<Transaction> {
    let block = parsed.blocks.get(block_index)?;
    let prefix_for = |kind: BlockPrefix| -> Option<String> {
        match kind {
            BlockPrefix::Paragraph => None,
            BlockPrefix::Bullet => Some("- ".to_string()),
            BlockPrefix::Ordered => Some("1. ".to_string()),
            BlockPrefix::Task => Some("- [ ] ".to_string()),
            BlockPrefix::Quote => Some("> ".to_string()),
        }
    };
    let quote_all_lines = |range: &Range<usize>, skip_first: bool| -> Vec<TextEdit> {
        let mut edits = Vec::new();
        let mut line_start = text[..range.start.min(text.len())]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let mut first = true;
        while line_start < range.end {
            if !(first && skip_first) && line_start < text.len() {
                edits.push(TextEdit::insert(line_start, "> "));
            }
            first = false;
            match text[line_start..].find('\n') {
                Some(i) => line_start += i + 1,
                None => break,
            }
        }
        edits
    };
    let strip_quote_lines = |range: &Range<usize>| -> Vec<TextEdit> {
        let mut edits = Vec::new();
        let mut line_start = text[..range.start.min(text.len())]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        while line_start < range.end {
            if let Some((s, e)) = quote_prefix_at(text, line_start) {
                if e <= range.end {
                    edits.push(TextEdit::delete(s, e));
                }
            }
            match text[line_start..].find('\n') {
                Some(i) => line_start += i + 1,
                None => break,
            }
        }
        edits
    };

    match &block.kind {
        BlockKind::Paragraph { .. } => match target {
            BlockPrefix::Paragraph => None,
            BlockPrefix::Quote => {
                let edits = quote_all_lines(&block.range, false);
                Some(Transaction::new("Convert to quote").edits(edits))
            }
            other => Some(Transaction::insert(
                "Convert block",
                block.range.start,
                prefix_for(other)?,
            )),
        },
        BlockKind::Heading {
            setext: false,
            marker,
            closing,
            ..
        } => {
            let prefix = prefix_for(target);
            let mut tx = Transaction::replace(
                "Convert block",
                marker.start,
                marker.end,
                prefix.clone().unwrap_or_default(),
            );
            if prefix.is_none() {
                if let Some(closing) = closing {
                    let mut start = closing.start;
                    while start > marker.end && matches!(text.as_bytes()[start - 1], b' ' | b'\t') {
                        start -= 1;
                    }
                    tx = tx.edit(TextEdit::delete(start, closing.end));
                }
            }
            if target == BlockPrefix::Quote {
                let edits = quote_all_lines(&block.range, true);
                tx = tx.edits(edits);
            }
            Some(tx)
        }
        BlockKind::Heading { setext: true, .. } => {
            let prefix = prefix_for(target).unwrap_or_default();
            let inner_start = block.range.start;
            let content_end = text[block.range.clone()]
                .find('\n')
                .map(|i| inner_start + i)
                .unwrap_or(block.range.end);
            let body = &text[inner_start..content_end];
            let replacement = if target == BlockPrefix::Quote {
                format!("> {body}")
            } else {
                format!("{prefix}{body}")
            };
            Some(Transaction::replace(
                "Convert block",
                block.range.start,
                block.range.end,
                replacement,
            ))
        }
        BlockKind::BlockQuote { .. } => {
            let mut edits = strip_quote_lines(&block.range);
            if let Some(prefix) = prefix_for(target) {
                edits.push(TextEdit::insert(block.range.start, prefix));
            }
            if edits.is_empty() {
                None
            } else {
                Some(Transaction::new("Convert block").edits(edits))
            }
        }
        BlockKind::List(list) => convert_list(text, list, target, block),
        BlockKind::CodeBlock(cb) => match target {
            BlockPrefix::Paragraph => {
                let body = text[cb.content.clone()].trim_end_matches(['\n', '\r']);
                Some(Transaction::replace(
                    "Convert code block to paragraph",
                    block.range.start,
                    block.range.end,
                    body.to_string(),
                ))
            }
            _ => None,
        },
        _ => None,
    }
}

fn convert_list(
    text: &str,
    list: &ListBlock,
    target: BlockPrefix,
    block: &Block,
) -> Option<Transaction> {
    let mut edits: Vec<TextEdit> = Vec::new();
    match target {
        BlockPrefix::Paragraph => {
            for item in &list.items {
                edits.push(TextEdit::delete(item.marker.start, item.marker.end));
            }
        }
        BlockPrefix::Quote => {
            for item in &list.items {
                edits.push(TextEdit::replace(item.marker.start, item.marker.end, "> "));
                let mut line_start = match text[item.range.start..].find('\n') {
                    Some(i) => item.range.start + i + 1,
                    None => continue,
                };
                while line_start < item.range.end {
                    edits.push(TextEdit::insert(line_start, "> "));
                    match text[line_start..].find('\n') {
                        Some(i) => line_start += i + 1,
                        None => break,
                    }
                }
            }
        }
        BlockPrefix::Bullet | BlockPrefix::Ordered | BlockPrefix::Task => {
            for (i, item) in list.items.iter().enumerate() {
                let indent = leading_whitespace(&text[item.marker.clone()]);
                let new_marker = match target {
                    BlockPrefix::Bullet => format!("{indent}- "),
                    BlockPrefix::Ordered => format!("{indent}{}. ", list.start as usize + i),
                    BlockPrefix::Task => {
                        let check = match item.task {
                            Some(true) => "x",
                            _ => " ",
                        };
                        format!("{indent}- [{check}] ")
                    }
                    _ => unreachable!(),
                };
                let old_len = item.marker.end.saturating_sub(item.marker.start);
                let new_len = new_marker.len();
                let delta = new_len as isize - old_len as isize;
                edits.push(TextEdit::replace(
                    item.marker.start,
                    item.marker.end,
                    new_marker,
                ));
                // Keep continuation and nested lines aligned with the new
                // marker width so the list structure survives the change.
                if delta != 0 {
                    let mut line_start = match text[item.range.start..].find('\n') {
                        Some(j) => item.range.start + j + 1,
                        None => continue,
                    };
                    while line_start < item.range.end && line_start <= text.len() {
                        let line = &text[line_start..item.range.end.min(text.len())];
                        if line.trim().is_empty() {
                            // Skip blank lines between loose items.
                            match text[line_start..].find('\n') {
                                Some(j) => {
                                    line_start += j + 1;
                                    continue;
                                }
                                None => break,
                            }
                        }
                        if delta > 0 {
                            edits.push(TextEdit::insert(line_start, " ".repeat(delta as usize)));
                        } else {
                            let remove = (-delta) as usize;
                            let spaces =
                                line.bytes().take_while(|b| *b == b' ').count().min(remove);
                            if spaces > 0 {
                                edits.push(TextEdit::delete(line_start, line_start + spaces));
                            }
                        }
                        match text[line_start..].find('\n') {
                            Some(j) => line_start += j + 1,
                            None => break,
                        }
                    }
                }
            }
        }
    }
    let _ = block;
    if edits.is_empty() {
        None
    } else {
        Some(Transaction::new("Convert list").edits(edits))
    }
}

/// Range of the blockquote prefix (`> `) at the start of the line beginning at
/// `line_start`, if present.
pub fn quote_prefix_at(text: &str, line_start: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut i = line_start;
    let mut spaces = 0;
    while i < bytes.len() && bytes[i] == b' ' && spaces < 3 {
        i += 1;
        spaces += 1;
    }
    if i < bytes.len() && bytes[i] == b'>' {
        let mut end = i + 1;
        if end < bytes.len() && (bytes[end] == b' ' || bytes[end] == b'\t') {
            end += 1;
        }
        Some((line_start, end))
    } else {
        None
    }
}

/// Delete a top-level block together with its surrounding blank lines.
pub fn delete_block(text: &str, block: &Block) -> Option<Transaction> {
    if block.range.start >= block.range.end && text.is_empty() {
        return None;
    }
    let bytes = text.as_bytes();
    let len = text.len();
    let mut start = block.range.start.min(len);
    let mut end = block.range.end.min(len);
    // Consume the newline terminating the block's last line and any blank
    // lines that follow it.
    while end < len && (bytes[end] == b'\n' || bytes[end] == b'\r') {
        end += 1;
    }
    loop {
        let line_end = text[end..].find('\n').map(|i| end + i + 1).unwrap_or(len);
        if text[end..line_end].trim().is_empty() && line_end > end {
            end = line_end;
        } else {
            break;
        }
    }
    if end >= len {
        // Last block: also swallow the blank lines that precede it.
        loop {
            if start == 0 {
                break;
            }
            // Find the start of the previous line.
            let prev_line_start = text[..start.saturating_sub(1)]
                .rfind('\n')
                .map(|i| i + 1)
                .unwrap_or(0);
            let prev_line = text[prev_line_start..start].trim();
            if prev_line.is_empty() && prev_line_start < start {
                start = prev_line_start;
            } else {
                break;
            }
        }
    }
    Some(Transaction::delete("Delete block", start, end))
}

/// Duplicate a top-level block directly below itself.
pub fn duplicate_block(text: &str, block: &Block) -> Option<Transaction> {
    let block_text = &text[block.range.clone()];
    Some(Transaction::insert(
        "Duplicate block",
        block.range.end,
        format!("\n\n{block_text}"),
    ))
}

/// Move top-level block `from` so that it ends up at index `to` (in the list
/// after removal). Returns `None` when the move is a no-op.
pub fn move_block(text: &str, parsed: &ParsedDoc, from: usize, to: usize) -> Option<Transaction> {
    let n = parsed.blocks.len();
    if from >= n || to >= n || from == to {
        return None;
    }
    let chunks = block_chunks(text, parsed);
    let from_chunk = chunks[from].clone();
    let chunk_text = text[from_chunk.clone()].to_string();
    // When moving the last block away, also swallow the blank line that
    // separated it from the previous block so no double newline is left at EOF.
    let mut delete_start = from_chunk.start;
    if from + 1 == n && from > 0 {
        let before = &text[..delete_start];
        if before.ends_with("\r\n") {
            delete_start -= 2;
        } else if before.ends_with('\n') {
            delete_start -= 1;
        }
    }
    let mut edits = vec![TextEdit::delete(delete_start, from_chunk.end)];
    if to < from {
        // Inserting before another block: the moved chunk must end with a
        // blank-line separator so it does not glue onto the next block.
        let mut insert_text = chunk_text;
        if !insert_text.ends_with("\n\n") {
            if insert_text.ends_with('\n') {
                insert_text.push('\n');
            } else {
                insert_text.push_str("\n\n");
            }
        }
        edits.push(TextEdit::insert(chunks[to].start, insert_text));
    } else {
        // Inserting after a block. If the destination is the final block its
        // chunk has no trailing separator, so add one before the moved text
        // and trim the moved chunk's trailing blank lines at end of file.
        if to + 1 == n {
            let insert_text = format!("\n{}\n", chunk_text.trim_end_matches(['\n', '\r']));
            edits.push(TextEdit::insert(chunks[to].end, insert_text));
        } else {
            edits.push(TextEdit::insert(chunks[to].end, chunk_text));
        }
    }
    Some(Transaction::new("Move block").edits(edits))
}

/// Source range of each top-level block extended through the blank lines that
/// separate it from the next block.
pub fn block_chunks(text: &str, parsed: &ParsedDoc) -> Vec<Range<usize>> {
    let mut chunks = Vec::with_capacity(parsed.blocks.len());
    for (i, block) in parsed.blocks.iter().enumerate() {
        let start = block.range.start.min(text.len());
        let end = if let Some(next) = parsed.blocks.get(i + 1) {
            next.range.start.min(text.len()).max(block.range.end)
        } else {
            text.len()
        };
        chunks.push(start..end);
    }
    chunks
}

/// Set the checked state of a task list checkbox (`[ ]` / `[x]`).
pub fn set_task_state(text: &str, checkbox: &Range<usize>, checked: bool) -> Option<Transaction> {
    let current = text.get(checkbox.clone())?;
    if current.len() < 3 || !current.starts_with('[') || !current.ends_with(']') {
        return None;
    }
    let replacement = if checked { "[x]" } else { "[ ]" };
    if current == replacement {
        return None;
    }
    Some(Transaction::replace(
        if checked {
            "Check task"
        } else {
            "Uncheck task"
        },
        checkbox.start,
        checkbox.end,
        replacement,
    ))
}

/// Replace the language info string of a fenced code block.
pub fn set_code_language(text: &str, block: &Block, lang: &str) -> Option<Transaction> {
    let BlockKind::CodeBlock(cb) = &block.kind else {
        return None;
    };
    let fence = cb.fence.as_ref()?;
    let raw = text.get(fence.clone())?;
    let indent_len = raw.len() - raw.trim_start().len();
    let rest = &raw[indent_len..];
    let fence_len = rest.chars().take_while(|c| *c == '`' || *c == '~').count();
    if fence_len == 0 {
        return None;
    }
    let new_line = format!(
        "{}{}{}",
        &raw[..indent_len],
        &rest[..fence_len],
        lang.trim()
    );
    Some(Transaction::replace(
        "Change code language",
        fence.start,
        fence.end,
        new_line,
    ))
}

/// Replace the content of a fenced/indented code block, ensuring it ends with
/// a newline so the closing fence stays on its own line.
pub fn set_code_content(text: &str, block: &Block, content: &str) -> Option<Transaction> {
    let BlockKind::CodeBlock(cb) = &block.kind else {
        return None;
    };
    let mut new_content = content.to_string();
    if cb.fenced && !new_content.is_empty() && !new_content.ends_with('\n') {
        new_content.push('\n');
    }
    if text[cb.content.clone()] == new_content {
        return None;
    }
    Some(Transaction::replace(
        "Edit code block",
        cb.content.start,
        cb.content.end,
        new_content,
    ))
}

// ---------------------------------------------------------------------------
// Structural Enter
// ---------------------------------------------------------------------------

/// Result of a structural Enter. `caret` is a byte offset in the document
/// after `tx` has been applied. When `synthetic` is true there is no parsed
/// block at `caret` yet (an empty paragraph slot), so the visual editor opens
/// a synthetic edit there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuralEnter {
    pub tx: Transaction,
    pub caret: usize,
    pub synthetic: bool,
}

fn preferred_newline(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    }
}

fn ends_with_blank_line(prefix: &str) -> bool {
    prefix.ends_with("\n\n") || prefix.ends_with("\r\n\r\n")
}

fn inline_marker_pair(text: &str, span: &InlineSpan, split: usize) -> Option<(String, String)> {
    let raw = text.get(span.range.clone())?;
    match &span.kind {
        InlineKind::Strong => {
            let d = if raw.starts_with("**") || raw.starts_with("__") {
                2
            } else {
                return None;
            };
            if raw.len() <= 2 * d {
                return None;
            }
            Some((raw[..d].to_string(), raw[raw.len() - d..].to_string()))
        }
        InlineKind::Emphasis => {
            let d = if raw.starts_with("**") || raw.starts_with("__") {
                2
            } else {
                1
            };
            if raw.len() <= 2 * d || !raw.is_char_boundary(d) {
                return None;
            }
            Some((raw[..d].to_string(), raw[raw.len() - d..].to_string()))
        }
        InlineKind::Strikethrough => {
            if raw.starts_with("~~") && raw.ends_with("~~") && raw.len() > 4 {
                Some(("~~".to_string(), "~~".to_string()))
            } else {
                None
            }
        }
        InlineKind::Code => {
            let ticks = raw.chars().take_while(|c| *c == '`').count();
            if ticks == 0 || raw.len() <= 2 * ticks {
                return None;
            }
            let close = raw
                .chars()
                .rev()
                .take_while(|c| *c == '`')
                .count()
                .max(ticks);
            Some(("`".repeat(ticks), "`".repeat(close)))
        }
        InlineKind::InlineMath | InlineKind::DisplayMath => {
            let d = if raw.starts_with("$$") { 2 } else { 1 };
            if raw.len() <= 2 * d || !raw.ends_with(&"$".repeat(d)) {
                return None;
            }
            Some(("$".repeat(d), "$".repeat(d)))
        }
        InlineKind::Link { .. } | InlineKind::Image { .. } => {
            let idx = raw.find("](")?;
            let label_end = span.range.start + idx;
            if split >= label_end {
                return None;
            }
            let open = if raw.starts_with("![") { "![" } else { "[" };
            Some((open.to_string(), raw[idx..].to_string()))
        }
        _ => None,
    }
}

/// Inline delimiters that must be closed on the left and reopened on the
/// right when a block is split or a selection is replaced inside inline spans.
fn inline_markers_between(
    text: &str,
    content: &Range<usize>,
    split: usize,
    right_start: usize,
) -> (String, String) {
    let spans = parse_inlines(text, content);
    let mut left: Vec<InlineSpan> = spans
        .iter()
        .filter(|s| s.range.start < split && split < s.range.end)
        .cloned()
        .collect();
    left.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.end)));
    let mut right: Vec<InlineSpan> = spans
        .iter()
        .filter(|s| s.range.start < right_start && right_start < s.range.end)
        .cloned()
        .collect();
    right.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.end)));
    let close_pairs: Vec<(String, String)> = left
        .iter()
        .filter_map(|s| inline_marker_pair(text, s, split))
        .collect();
    let mut close = String::new();
    for (_, c) in close_pairs.iter().rev() {
        close.push_str(c);
    }
    let open_pairs: Vec<(String, String)> = right
        .iter()
        .filter_map(|s| inline_marker_pair(text, s, right_start))
        .collect();
    let mut open = String::new();
    for (o, _) in open_pairs.iter() {
        open.push_str(o);
    }
    (close, open)
}

fn list_item_for_content(list: &ListBlock, content_start: usize) -> Option<(usize, &ListItem)> {
    for (i, item) in list.items.iter().enumerate() {
        if item.content_start == content_start {
            return Some((i, item));
        }
        for child in &item.children {
            if let Some(c) = child.editable_content() {
                if c.start == content_start {
                    return Some((i, item));
                }
            }
        }
    }
    None
}

fn next_list_marker(text: &str, list: &ListBlock, item: &ListItem) -> String {
    let raw = text.get(item.marker.clone()).unwrap_or("");
    if list.ordered {
        if let Some(start) = raw.find(|c: char| c.is_ascii_digit()) {
            let end = raw[start..]
                .find(|c: char| !c.is_ascii_digit())
                .map(|i| start + i)
                .unwrap_or(raw.len());
            if let Ok(n) = raw[start..end].parse::<u32>() {
                return format!("{}{}{}", &raw[..start], n + 1, &raw[end..]);
            }
        }
    }
    if let Some(cb) = &item.checkbox {
        let rel_start = cb.start.saturating_sub(item.marker.start);
        let rel_end = cb.end.saturating_sub(item.marker.start);
        if rel_start <= rel_end
            && rel_end <= raw.len()
            && raw.is_char_boundary(rel_start)
            && raw.is_char_boundary(rel_end)
        {
            return format!("{}[ ]{}", &raw[..rel_start], &raw[rel_end..]);
        }
    }
    raw.to_string()
}

/// Compute the source-preserving edit for Enter inside an inline-editable
/// block. Splits paragraphs, splits headings (creating a paragraph below) and
/// continues or exits common bullet/ordered/task list items.
pub fn structural_enter(
    text: &str,
    parsed: &ParsedDoc,
    top_block: usize,
    content: &Range<usize>,
    split: usize,
) -> Option<StructuralEnter> {
    structural_enter_selected(text, parsed, top_block, content, split, None)
}

/// Like [`structural_enter`], and optionally replaces a non-empty selection
/// with the paragraph break or continued list item in the same transaction.
pub fn structural_enter_selected(
    text: &str,
    parsed: &ParsedDoc,
    top_block: usize,
    content: &Range<usize>,
    split: usize,
    selection: Option<Range<usize>>,
) -> Option<StructuralEnter> {
    let block = parsed.blocks.get(top_block)?;
    let selection = selection.filter(|r| r.start < r.end);
    let (split, right_start) = match selection {
        Some(sel) => {
            if sel.start < content.start
                || sel.end > content.end
                || sel.start > sel.end
                || sel.end > text.len()
                || !text.is_char_boundary(sel.start)
                || !text.is_char_boundary(sel.end)
            {
                return None;
            }
            (sel.start, sel.end)
        }
        None => (split, split),
    };
    if split < content.start
        || split > content.end
        || right_start > content.end
        || split > text.len()
        || !text.is_char_boundary(split)
    {
        return None;
    }
    let has_selection = right_start > split;
    let nl = preferred_newline(text);
    match &block.kind {
        BlockKind::Paragraph { .. } => {
            if !has_selection && split == content.start {
                let tx =
                    Transaction::insert("Paragraph break", block.range.start, format!("{nl}{nl}"));
                return Some(StructuralEnter {
                    tx,
                    caret: block.range.start,
                    synthetic: true,
                });
            }
            if !has_selection && split == content.end {
                let at = block.range.end;
                let tx = Transaction::insert("Paragraph break", at, format!("{nl}{nl}"));
                return Some(StructuralEnter {
                    tx,
                    caret: at + nl.len() * 2,
                    synthetic: true,
                });
            }
            let (close, open) = inline_markers_between(text, content, split, right_start);
            let insert = format!("{close}{nl}{nl}{open}");
            let tx = Transaction::new("Paragraph break").edit(TextEdit::replace(
                split,
                right_start,
                insert,
            ));
            Some(StructuralEnter {
                tx,
                caret: split + close.len() + nl.len() * 2 + open.len(),
                synthetic: false,
            })
        }
        BlockKind::Heading { .. } => {
            if !has_selection && split == content.start {
                let tx =
                    Transaction::insert("Heading break", block.range.start, format!("{nl}{nl}"));
                return Some(StructuralEnter {
                    tx,
                    caret: block.range.start,
                    synthetic: true,
                });
            }
            if !has_selection && split == content.end {
                let at = block.range.end;
                let tx = Transaction::insert("Heading break", at, format!("{nl}{nl}"));
                return Some(StructuralEnter {
                    tx,
                    caret: at + nl.len() * 2,
                    synthetic: true,
                });
            }
            let (close, open) = inline_markers_between(text, content, split, right_start);
            let right = &text[right_start..content.end];
            let insert = format!("{nl}{nl}{open}{right}");
            let tx = Transaction::new("Heading break")
                .edit(TextEdit::replace(split, content.end, close.clone()))
                .edit(TextEdit::insert(block.range.end, insert));
            let delta = close.len() as isize - (content.end - split) as isize;
            let insert_start = (block.range.end as isize + delta).max(0) as usize;
            Some(StructuralEnter {
                tx,
                caret: insert_start + nl.len() * 2 + open.len(),
                synthetic: false,
            })
        }
        BlockKind::List(list) => {
            let (_item_idx, item) = list_item_for_content(list, content.start)?;
            let content_text = text.get(content.clone()).unwrap_or("");
            if content_text.trim().is_empty() && !has_selection {
                let line_start = item.marker.start;
                let rest = &text[line_start..];
                let line_len = rest.find('\n').map(|i| i + 1).unwrap_or(rest.len());
                let next_start = line_start + line_len;
                let prefix = &text[..line_start];
                let suffix = &text[next_start..];
                let leading = if prefix.is_empty() || ends_with_blank_line(prefix) {
                    ""
                } else {
                    nl
                };
                let trailing = if suffix.is_empty() {
                    String::new()
                } else {
                    format!("{nl}{nl}")
                };
                let insert = format!("{leading}{trailing}");
                let tx = Transaction::new("Exit list")
                    .edit(TextEdit::delete(line_start, next_start))
                    .edit(TextEdit::insert(line_start, insert));
                return Some(StructuralEnter {
                    tx,
                    caret: line_start + leading.len(),
                    synthetic: true,
                });
            }
            let new_marker = next_list_marker(text, list, item);
            let (close, open) = inline_markers_between(text, content, split, right_start);
            let insert = format!("{close}{nl}{new_marker}{open}");
            let tx = Transaction::new("Continue list").edit(TextEdit::replace(
                split,
                right_start,
                insert,
            ));
            Some(StructuralEnter {
                tx,
                caret: split + close.len() + nl.len() + new_marker.len() + open.len(),
                synthetic: false,
            })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

/// Identifies a row in a table: `None` is the header row, `Some(i)` is body
/// row `i`.
pub type RowRef = Option<usize>;

fn table_row(table: &TableBlock, row: RowRef) -> Option<&TableRow> {
    match row {
        None => Some(&table.header),
        Some(i) => table.rows.get(i),
    }
}

/// Replace the content of one table cell.
pub fn table_set_cell(
    text: &str,
    table: &TableBlock,
    row: RowRef,
    col: usize,
    content: &str,
) -> Option<Transaction> {
    let cell = table_row(table, row)?.cells.get(col)?;
    if &text[cell.content.clone()] == content {
        return None;
    }
    Some(Transaction::replace(
        "Edit table cell",
        cell.content.start,
        cell.content.end,
        content,
    ))
}

fn line_end_including_newline(text: &str, offset: usize) -> usize {
    match text[offset.min(text.len())..].find('\n') {
        Some(i) => offset + i + 1,
        None => text.len(),
    }
}

fn table_eol_at(text: &str, content_end: usize) -> Option<&'static str> {
    let bytes = text.as_bytes();
    if content_end + 1 < bytes.len()
        && bytes[content_end] == b'\r'
        && bytes[content_end + 1] == b'\n'
    {
        Some("\r\n")
    } else if content_end < bytes.len() && bytes[content_end] == b'\n' {
        Some("\n")
    } else {
        None
    }
}

fn table_line_ending(text: &str, table: &TableBlock) -> &'static str {
    table_eol_at(text, table.header.range.end)
        .or_else(|| table_eol_at(text, table.delimiter.end))
        .or_else(|| {
            table
                .rows
                .iter()
                .find_map(|row| table_eol_at(text, row.range.end))
        })
        .unwrap_or_else(|| crate::text::detect_eol(text))
}

fn format_table_row(cells: &[String]) -> String {
    format!("| {} |", cells.join(" | "))
}

fn delimiter_row(alignments: &[Alignment]) -> String {
    let cells: Vec<String> = alignments.iter().map(|a| a.marker().to_string()).collect();
    format!("| {} |", cells.join(" | "))
}

/// Insert an empty body row above or below `row` (`None` = header).
pub fn table_insert_row(
    text: &str,
    table: &TableBlock,
    row: RowRef,
    below: bool,
) -> Option<Transaction> {
    let cols = table.column_count().max(1);
    let new_row = format_table_row(&vec![String::new(); cols]);
    let eol = table_line_ending(text, table);
    match row {
        None => {
            // Rows always go after the delimiter row when inserting relative
            // to the header.
            if let Some(first) = table.rows.first() {
                let pos = first.range.start;
                Some(Transaction::replace(
                    "Insert table row",
                    pos,
                    pos,
                    format!("{new_row}{eol}"),
                ))
            } else {
                let pos = line_end_including_newline(text, table.delimiter.end);
                if pos >= text.len() && !text.ends_with('\n') {
                    Some(Transaction::replace(
                        "Insert table row",
                        text.len(),
                        text.len(),
                        format!("{eol}{new_row}"),
                    ))
                } else {
                    Some(Transaction::replace(
                        "Insert table row",
                        pos,
                        pos,
                        format!("{new_row}{eol}"),
                    ))
                }
            }
        }
        Some(i) => {
            let target = table.rows.get(i)?;
            if below {
                let pos = line_end_including_newline(text, target.range.end);
                if pos >= text.len() && !text.ends_with('\n') {
                    Some(Transaction::replace(
                        "Insert table row",
                        text.len(),
                        text.len(),
                        format!("{eol}{new_row}"),
                    ))
                } else {
                    Some(Transaction::replace(
                        "Insert table row",
                        pos,
                        pos,
                        format!("{new_row}{eol}"),
                    ))
                }
            } else {
                let pos = target.range.start;
                Some(Transaction::replace(
                    "Insert table row",
                    pos,
                    pos,
                    format!("{new_row}{eol}"),
                ))
            }
        }
    }
}

/// Delete a body row (the header cannot be deleted).
pub fn table_delete_row(text: &str, table: &TableBlock, row: usize) -> Option<Transaction> {
    let target = table.rows.get(row)?;
    let start = target.range.start;
    let mut end = line_end_including_newline(text, target.range.end);
    if end <= start {
        return None;
    }
    if end > text.len() {
        end = text.len();
    }
    // If this is the final line without a trailing newline, remove the
    // preceding newline instead (including the \r of a CRLF pair).
    if end == text.len() && !text.ends_with('\n') && start > 0 {
        let bytes = text.as_bytes();
        let delete_start = if start >= 2 && bytes[start - 1] == b'\n' && bytes[start - 2] == b'\r' {
            start - 2
        } else if bytes[start - 1] == b'\n' {
            start - 1
        } else {
            start
        };
        return Some(Transaction::delete("Delete table row", delete_start, end));
    }
    Some(Transaction::delete("Delete table row", start, end))
}

struct RawRowLayout {
    line: Range<usize>,
    cells: Vec<Range<usize>>,
    leading_pipe: bool,
    trailing_pipe: bool,
}

/// Raw cell spans for a table row line, mirroring `split_table_cells` so
/// escaped pipes and missing outer pipes stay intact.
fn raw_row_layout(text: &str, line: &Range<usize>) -> RawRowLayout {
    let start = line.start.min(text.len());
    let end = line.end.min(text.len()).max(start);
    let raw = &text[start..end];
    let bytes = raw.as_bytes();
    let mut cells = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    let mut leading_pipe = false;
    if i < bytes.len() && bytes[i] == b'|' {
        leading_pipe = true;
        i += 1;
    }
    let mut cell_start = i;
    let mut ended_with_pipe = false;
    let mut j = i;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => {
                j += 2;
                continue;
            }
            b'|' => {
                cells.push(start + cell_start..start + j);
                cell_start = j + 1;
                ended_with_pipe = true;
                j += 1;
            }
            _ => {
                ended_with_pipe = false;
                j += 1;
            }
        }
    }
    let tail_end = bytes.len();
    if !ended_with_pipe || cell_start < tail_end {
        let cell_start_abs = start + cell_start.min(raw.len());
        let cell_end_abs = start + tail_end;
        let is_blank_tail = ended_with_pipe
            && text
                .get(cell_start_abs..cell_end_abs)
                .map(str::trim)
                .map(str::is_empty)
                .unwrap_or(true);
        if !is_blank_tail {
            cells.push(cell_start_abs..cell_end_abs);
        }
    }
    RawRowLayout {
        line: start..end,
        cells,
        leading_pipe,
        trailing_pipe: ended_with_pipe,
    }
}

fn raw_cell_padding(raw: &str) -> usize {
    raw.bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .count()
}

fn table_insert_cell_edit(
    text: &str,
    line: &Range<usize>,
    at: usize,
    marker: &str,
) -> Option<TextEdit> {
    let layout = raw_row_layout(text, line);
    if at < layout.cells.len() {
        let cell = layout.cells[at].clone();
        let raw = text.get(cell.clone())?;
        let pos = cell.start + raw_cell_padding(raw);
        if at == 0 && !layout.leading_pipe && marker.is_empty() {
            return Some(TextEdit::insert(pos, "| | ".to_string()));
        }
        return Some(TextEdit::insert(pos, format!("{marker} | ")));
    }
    let insert = if layout.trailing_pipe {
        format!(" {marker} |")
    } else if layout.cells.is_empty() {
        format!("| {marker} |")
    } else {
        format!(" | {marker} |")
    };
    Some(TextEdit::insert(layout.line.end, insert))
}

fn table_delete_cell_edit(
    text: &str,
    line: &Range<usize>,
    col: usize,
    remaining_cols: usize,
) -> Option<TextEdit> {
    let layout = raw_row_layout(text, line);
    let count = layout.cells.len();
    if col >= count {
        return None;
    }
    if count == 1 {
        let raw = text.get(line.clone())?;
        let indent_len = raw
            .bytes()
            .take_while(|b| *b == b' ' || *b == b'\t')
            .count();
        let replacement = format!(
            "{}{}",
            &raw[..indent_len],
            format_table_row(&vec![String::new(); remaining_cols.max(1)])
        );
        if raw == replacement {
            return None;
        }
        return Some(TextEdit::replace(line.start, line.end, replacement));
    }
    let cell = layout.cells[col].clone();
    let start = cell.start;
    let mut end = cell.end;
    if end < layout.line.end && text.as_bytes().get(end) == Some(&b'|') {
        end += 1;
    }
    if end <= start {
        return None;
    }
    Some(TextEdit::delete(start, end))
}

/// Insert an empty column to the left or right of `col` without rewriting
/// untouched cells, spacing, escaping or line endings.
pub fn table_insert_column(
    text: &str,
    table: &TableBlock,
    col: usize,
    right: bool,
) -> Option<Transaction> {
    let cols = table.column_count();
    let at = if right { col.saturating_add(1) } else { col }.min(cols);
    let mut edits = Vec::new();
    if let Some(edit) = table_insert_cell_edit(text, &table.header.range, at, "") {
        edits.push(edit);
    }
    if let Some(edit) = table_insert_cell_edit(text, &table.delimiter, at, "---") {
        edits.push(edit);
    }
    for row in &table.rows {
        if let Some(edit) = table_insert_cell_edit(text, &row.range, at, "") {
            edits.push(edit);
        }
    }
    if edits.is_empty() {
        None
    } else {
        Some(Transaction::new("Insert table column").edits(edits))
    }
}

/// Delete a column. Returns `None` when it is the only column.
pub fn table_delete_column(text: &str, table: &TableBlock, col: usize) -> Option<Transaction> {
    let cols = table.column_count();
    if cols <= 1 || col >= cols {
        return None;
    }
    let remaining = cols - 1;
    let mut edits = Vec::new();
    if let Some(edit) = table_delete_cell_edit(text, &table.header.range, col, remaining) {
        edits.push(edit);
    }
    if let Some(edit) = table_delete_cell_edit(text, &table.delimiter, col, remaining) {
        edits.push(edit);
    }
    for row in &table.rows {
        if let Some(edit) = table_delete_cell_edit(text, &row.range, col, remaining) {
            edits.push(edit);
        }
    }
    if edits.is_empty() {
        None
    } else {
        Some(Transaction::new("Delete table column").edits(edits))
    }
}

/// Set the alignment of a column by rewriting only the delimiter row.
pub fn table_set_alignment(
    text: &str,
    table: &TableBlock,
    col: usize,
    alignment: Alignment,
) -> Option<Transaction> {
    let cols = table.column_count().max(1);
    if col >= cols {
        return None;
    }
    let mut alignments = table.alignments.clone();
    alignments.resize(cols, Alignment::None);
    alignments[col] = alignment;
    let new_delimiter = delimiter_row(&alignments);
    if text[table.delimiter.clone()] == new_delimiter {
        return None;
    }
    Some(Transaction::replace(
        "Change column alignment",
        table.delimiter.start,
        table.delimiter.end,
        new_delimiter,
    ))
}

/// Cycle a column's alignment (default → left → center → right → default).
pub fn table_cycle_alignment(text: &str, table: &TableBlock, col: usize) -> Option<Transaction> {
    let cols = table.column_count().max(1);
    if col >= cols {
        return None;
    }
    let current = table
        .alignments
        .get(col)
        .copied()
        .unwrap_or(Alignment::None);
    table_set_alignment(text, table, col, current.cycle())
}

/// A fresh GFM table snippet with `cols` columns and one empty body row.
pub fn table_snippet(cols: usize) -> String {
    let cols = cols.clamp(1, 12);
    let header: Vec<String> = (1..=cols).map(|i| format!("Column {i}")).collect();
    let delimiter: Vec<String> = (0..cols).map(|_| "---".to_string()).collect();
    let empty: Vec<String> = (0..cols).map(|_| String::new()).collect();
    format!(
        "{}\n{}\n{}\n",
        format_table_row(&header),
        format_table_row(&delimiter),
        format_table_row(&empty)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::parse_markdown;

    fn apply(text: &str, tx: &Transaction) -> String {
        tx.apply_to_string(text)
    }

    #[test]
    fn paragraph_to_list_and_quote_and_back() {
        let text = "Hello world\n";
        let parsed = parse_markdown(text);
        let tx = set_block_prefix(text, &parsed, 0, BlockPrefix::Bullet).unwrap();
        assert_eq!(apply(text, &tx), "- Hello world\n");
        let tx = set_block_prefix(text, &parsed, 0, BlockPrefix::Task).unwrap();
        assert_eq!(apply(text, &tx), "- [ ] Hello world\n");
        let tx = set_block_prefix(text, &parsed, 0, BlockPrefix::Quote).unwrap();
        assert_eq!(apply(text, &tx), "> Hello world\n");

        let quoted = "> line one\n> line two\n";
        let parsed = parse_markdown(quoted);
        let tx = set_block_prefix(quoted, &parsed, 0, BlockPrefix::Paragraph).unwrap();
        assert_eq!(apply(quoted, &tx), "line one\nline two\n");
    }

    #[test]
    fn multi_line_paragraph_to_quote() {
        let text = "line one\nline two\n";
        let parsed = parse_markdown(text);
        let tx = set_block_prefix(text, &parsed, 0, BlockPrefix::Quote).unwrap();
        assert_eq!(apply(text, &tx), "> line one\n> line two\n");
    }

    #[test]
    fn list_conversions() {
        let text = "- a\n- b\n";
        let parsed = parse_markdown(text);
        let tx = set_block_prefix(text, &parsed, 0, BlockPrefix::Ordered).unwrap();
        assert_eq!(apply(text, &tx), "1. a\n2. b\n");
        let tx = set_block_prefix(text, &parsed, 0, BlockPrefix::Paragraph).unwrap();
        assert_eq!(apply(text, &tx), "a\nb\n");
        let tasks = "- [x] a\n- [ ] b\n";
        let parsed_tasks = parse_markdown(tasks);
        let tx = set_block_prefix(tasks, &parsed_tasks, 0, BlockPrefix::Bullet).unwrap();
        assert_eq!(apply(tasks, &tx), "- a\n- b\n");
    }

    #[test]
    fn delete_block_handles_middle_and_last() {
        let text = "one\n\ntwo\n\nthree\n";
        let parsed = parse_markdown(text);
        let tx = delete_block(text, &parsed.blocks[1]).unwrap();
        assert_eq!(apply(text, &tx), "one\n\nthree\n");
        let tx = delete_block(text, &parsed.blocks[2]).unwrap();
        assert_eq!(apply(text, &tx), "one\n\ntwo\n");
        let tx = delete_block(text, &parsed.blocks[0]).unwrap();
        assert_eq!(apply(text, &tx), "two\n\nthree\n");
    }

    #[test]
    fn duplicate_block_inserts_below() {
        let text = "one\n\ntwo\n";
        let parsed = parse_markdown(text);
        let tx = duplicate_block(text, &parsed.blocks[0]).unwrap();
        assert_eq!(apply(text, &tx), "one\n\none\n\ntwo\n");
    }

    #[test]
    fn move_block_down_and_up() {
        let text = "# A\n\ntext b\n\n- c\n";
        let parsed = parse_markdown(text);
        // Move A to the end.
        let tx = move_block(text, &parsed, 0, 2).unwrap();
        assert_eq!(apply(text, &tx), "text b\n\n- c\n\n# A\n");
        // Move last block to the top.
        let tx = move_block(text, &parsed, 2, 0).unwrap();
        assert_eq!(apply(text, &tx), "- c\n\n# A\n\ntext b\n");
        // Move middle up by one.
        let tx = move_block(text, &parsed, 1, 0).unwrap();
        assert_eq!(apply(text, &tx), "text b\n\n# A\n\n- c\n");
        assert!(move_block(text, &parsed, 1, 1).is_none());
    }

    #[test]
    fn code_language_and_content() {
        let text = "```js\nlet x = 1;\n```\n";
        let parsed = parse_markdown(text);
        let tx = set_code_language(text, &parsed.blocks[0], "rust").unwrap();
        assert_eq!(apply(text, &tx), "```rust\nlet x = 1;\n```\n");
        let tx = set_code_language(text, &parsed.blocks[0], "").unwrap();
        assert_eq!(apply(text, &tx), "```\nlet x = 1;\n```\n");
        let tx = set_code_content(text, &parsed.blocks[0], "let y = 2;").unwrap();
        assert_eq!(apply(text, &tx), "```js\nlet y = 2;\n```\n");
    }

    #[test]
    fn table_cell_edit_is_targeted() {
        let text = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_set_cell(text, t, Some(0), 1, "two").unwrap();
        assert_eq!(apply(text, &tx), "| A | B |\n| --- | --- |\n| 1 | two |\n");
        let tx = table_set_cell(text, t, None, 0, "Alpha").unwrap();
        assert_eq!(
            apply(text, &tx),
            "| Alpha | B |\n| --- | --- |\n| 1 | 2 |\n"
        );
    }

    #[test]
    fn table_row_append_without_trailing_newline() {
        let text = "| A | B |\n| --- | --- |\n| 1 | 2 |";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_insert_row(text, t, Some(0), true).unwrap();
        assert_eq!(
            apply(text, &tx),
            "| A | B |\n| --- | --- |\n| 1 | 2 |\n|  |  |"
        );
    }

    #[test]
    fn table_cell_edit_preserves_crlf_spacing_and_escapes() {
        let text = "|  Name  | Note \\| x |\r\n| --- | --- |\r\n|  a \\| b  |  7  |\r\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_set_cell(text, t, Some(0), 0, "new").unwrap();
        assert_eq!(
            apply(text, &tx),
            "|  Name  | Note \\| x |\r\n| --- | --- |\r\n|  new  |  7  |\r\n"
        );
        assert!(table_set_cell(text, t, Some(0), 0, "a \\| b").is_none());
    }

    #[test]
    fn table_column_insert_preserves_spacing_escaping_and_crlf() {
        let text = "|  Name  | Note \\| x |  Qty |\r\n| :---: |  ---  | ---: |\r\n|  Alpha  | a \\| b |  7  |\r\n| Beta | x | 8 |\r\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_insert_column(text, t, 0, true).unwrap();
        let expected = apply(text, &tx);
        assert_eq!(
            expected,
            "|  Name  |  | Note \\| x |  Qty |\r\n| :---: |  --- | ---  | ---: |\r\n|  Alpha  |  | a \\| b |  7  |\r\n| Beta |  | x | 8 |\r\n"
        );
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(
            nt.alignments,
            vec![
                Alignment::Center,
                Alignment::None,
                Alignment::None,
                Alignment::Right
            ]
        );
        let header: Vec<&str> = nt
            .header
            .cells
            .iter()
            .map(|c| &expected[c.content.clone()])
            .collect();
        assert_eq!(header, vec!["Name", "", "Note \\| x", "Qty"]);
        assert_eq!(nt.rows.len(), 2);
        assert_eq!(&expected[nt.rows[0].cells[2].content.clone()], "a \\| b");
        assert_eq!(&expected[nt.rows[1].cells[3].content.clone()], "8");
    }

    #[test]
    fn table_column_delete_preserves_other_cells_and_crlf() {
        let text = "|  Name  | Note \\| x |  Qty |\r\n| :---: |  ---  | ---: |\r\n|  Alpha  | a \\| b |  7  |\r\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_delete_column(text, t, 1).unwrap();
        let expected = apply(text, &tx);
        assert_eq!(
            expected,
            "|  Name  |  Qty |\r\n| :---: | ---: |\r\n|  Alpha  |  7  |\r\n"
        );
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(nt.alignments, vec![Alignment::Center, Alignment::Right]);
        assert_eq!(&expected[nt.header.cells[0].content.clone()], "Name");
        assert_eq!(&expected[nt.header.cells[1].content.clone()], "Qty");
        assert_eq!(&expected[nt.rows[0].cells[0].content.clone()], "Alpha");
        assert_eq!(&expected[nt.rows[0].cells[1].content.clone()], "7");

        let tx = table_delete_column(text, t, 2).unwrap();
        let expected = apply(text, &tx);
        assert_eq!(
            expected,
            "|  Name  | Note \\| x |\r\n| :---: |  ---  |\r\n|  Alpha  | a \\| b |\r\n"
        );
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(nt.alignments, vec![Alignment::Center, Alignment::None]);
        assert_eq!(&expected[nt.rows[0].cells[1].content.clone()], "a \\| b");
    }

    #[test]
    fn table_row_operations_preserve_crlf() {
        let text = "| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n| 3 | 4 |\r\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_insert_row(text, t, Some(0), true).unwrap();
        assert_eq!(
            apply(text, &tx),
            "| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n|  |  |\r\n| 3 | 4 |\r\n"
        );
        let tx = table_delete_row(text, t, 0).unwrap();
        assert_eq!(
            apply(text, &tx),
            "| A | B |\r\n| --- | --- |\r\n| 3 | 4 |\r\n"
        );

        let no_nl = "| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n| 3 | 4 |";
        let parsed = parse_markdown(no_nl);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_insert_row(no_nl, t, Some(1), true).unwrap();
        assert_eq!(
            apply(no_nl, &tx),
            "| A | B |\r\n| --- | --- |\r\n| 1 | 2 |\r\n| 3 | 4 |\r\n|  |  |"
        );
        let tx = table_delete_row(no_nl, t, 1).unwrap();
        assert_eq!(apply(no_nl, &tx), "| A | B |\r\n| --- | --- |\r\n| 1 | 2 |");
    }

    #[test]
    fn table_row_insert_keeps_neighbor_bytes() {
        let text = "|  A  | B \\| C |\r\n| :--- | ---: |\r\n| 1  | x \\| y |\r\n| 2 | z |\r\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_insert_row(text, t, Some(0), true).unwrap();
        assert_eq!(
            apply(text, &tx),
            "|  A  | B \\| C |\r\n| :--- | ---: |\r\n| 1  | x \\| y |\r\n|  |  |\r\n| 2 | z |\r\n"
        );
        let tx = table_insert_row(text, t, Some(1), false).unwrap();
        assert_eq!(
            apply(text, &tx),
            "|  A  | B \\| C |\r\n| :--- | ---: |\r\n| 1  | x \\| y |\r\n|  |  |\r\n| 2 | z |\r\n"
        );
    }

    #[test]
    fn table_pipe_less_column_operations_preserve_cells() {
        let text = "Name | Score\n:--- | ---:\nAda | 10\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_insert_column(text, t, 1, true).unwrap();
        let expected = apply(text, &tx);
        assert_eq!(
            expected,
            "Name | Score |  |\n:--- | ---: | --- |\nAda | 10 |  |\n"
        );
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(
            nt.alignments,
            vec![Alignment::Left, Alignment::Right, Alignment::None]
        );
        assert_eq!(nt.header.cells.len(), 3);
        assert_eq!(&expected[nt.header.cells[1].content.clone()], "Score");

        let tx = table_insert_column(text, t, 0, false).unwrap();
        let expected = apply(text, &tx);
        assert_eq!(
            expected,
            "| | Name | Score\n--- | :--- | ---:\n| | Ada | 10\n"
        );
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(
            nt.alignments,
            vec![Alignment::None, Alignment::Left, Alignment::Right]
        );
        let header: Vec<&str> = nt
            .header
            .cells
            .iter()
            .map(|c| &expected[c.content.clone()])
            .collect();
        assert_eq!(header, vec!["", "Name", "Score"]);

        let tight = "Name|Score\n:---|---:\nAda|10\n";
        let parsed = parse_markdown(tight);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_delete_column(tight, t, 1).unwrap();
        let expected = apply(tight, &tx);
        assert_eq!(expected, "Name|\n:---|\nAda|\n");
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!("expected a one-column table, got {:?}", reparsed.blocks);
        };
        assert_eq!(nt.column_count(), 1);
        assert_eq!(&expected[nt.header.cells[0].content.clone()], "Name");
        assert_eq!(&expected[nt.rows[0].cells[0].content.clone()], "Ada");

        let headed = "A | B\n--- | ---\n1 | 2\n";
        let parsed = parse_markdown(headed);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_delete_column(headed, t, 1).unwrap();
        let expected = apply(headed, &tx);
        assert_eq!(expected, "A |\n--- |\n1 |\n");
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!("expected a one-column table, got {:?}", reparsed.blocks);
        };
        assert_eq!(nt.column_count(), 1);
        assert_eq!(nt.alignments, vec![Alignment::None]);
        assert_eq!(&expected[nt.rows[0].cells[0].content.clone()], "1");
    }

    #[test]
    fn table_ragged_rows_keep_table_valid_on_column_edits() {
        let text = "| A | B | C |\n| --- | --- | --- |\n| only |\n| x | y | z |\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(t.rows[0].cells.len(), 1);
        let tx = table_delete_column(text, t, 1).unwrap();
        let expected = apply(text, &tx);
        assert_eq!(expected, "| A | C |\n| --- | --- |\n| only |\n| x | z |\n");
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(nt.column_count(), 2);
        assert_eq!(&expected[nt.rows[0].cells[0].content.clone()], "only");
        assert_eq!(&expected[nt.rows[1].cells[1].content.clone()], "z");

        let tx = table_insert_column(text, t, 1, false).unwrap();
        let expected = apply(text, &tx);
        assert_eq!(
            expected,
            "| A |  | B | C |\n| --- | --- | --- | --- |\n| only |  |\n| x |  | y | z |\n"
        );
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(nt.column_count(), 4);
        assert_eq!(&expected[nt.rows[0].cells[0].content.clone()], "only");
        assert_eq!(&expected[nt.rows[1].cells[2].content.clone()], "y");
    }

    #[test]
    fn table_single_cell_ragged_row_delete_keeps_empty_row() {
        let text = "| A | B |\n| --- | --- |\n| only |\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_delete_column(text, t, 0).unwrap();
        let expected = apply(text, &tx);
        assert_eq!(expected, "| B |\n| --- |\n|  |\n");
        let reparsed = parse_markdown(&expected);
        let BlockKind::Table(nt) = &reparsed.blocks[0].kind else {
            panic!();
        };
        assert_eq!(nt.column_count(), 1);
        assert_eq!(&expected[nt.rows[0].cells[0].content.clone()], "");
    }

    #[test]
    fn table_snippet_parses_with_requested_columns() {
        for (requested, cols) in [(0, 1), (1, 1), (3, 3), (12, 12), (13, 12)] {
            let snippet = table_snippet(requested);
            let parsed = parse_markdown(&snippet);
            assert_eq!(
                parsed.blocks.len(),
                1,
                "snippet for {requested}: {snippet:?}"
            );
            let BlockKind::Table(t) = &parsed.blocks[0].kind else {
                panic!("snippet for {requested} must parse as a table: {snippet:?}");
            };
            assert_eq!(t.column_count(), cols, "snippet for {requested}");
            let header: Vec<&str> = t
                .header
                .cells
                .iter()
                .map(|c| &snippet[c.content.clone()])
                .collect();
            let expected: Vec<String> = (1..=cols).map(|i| format!("Column {i}")).collect();
            assert_eq!(
                header,
                expected.iter().map(String::as_str).collect::<Vec<_>>(),
                "snippet for {requested}"
            );
            assert_eq!(t.rows.len(), 1);
            assert!(t.rows[0]
                .cells
                .iter()
                .all(|c| snippet[c.content.clone()].is_empty()));
        }
    }

    #[test]
    fn inline_link_and_image() {
        let text = "see docs here";
        let tx = insert_link(text, &(4..8), "https://example.com", None).unwrap();
        assert_eq!(apply(text, &tx), "see [docs](https://example.com) here");
        let tx = insert_image(text, &(4..4), "pic.png", "A picture").unwrap();
        assert_eq!(apply(text, &tx), "see ![A picture](pic.png)docs here");
    }

    #[test]
    fn structural_enter_splits_paragraphs_and_keeps_inline_syntax() {
        let text = "Hello world\n\nNext\n";
        let parsed = parse_markdown(text);
        let content = parsed.blocks[0].editable_content().unwrap();
        let out = structural_enter(text, &parsed, 0, &content, 5).unwrap();
        assert_eq!(apply(text, &out.tx), "Hello\n\n world\n\nNext\n");
        assert_eq!(out.caret, 7);
        assert!(!out.synthetic);

        let bold = "Hello **bold** world\n";
        let parsed_bold = parse_markdown(bold);
        let content_bold = parsed_bold.blocks[0].editable_content().unwrap();
        let out = structural_enter(bold, &parsed_bold, 0, &content_bold, 10).unwrap();
        assert_eq!(apply(bold, &out.tx), "Hello **bo**\n\n**ld** world\n");
        assert!(!out.synthetic);

        let start = structural_enter(text, &parsed, 0, &content, 0).unwrap();
        assert_eq!(apply(text, &start.tx), "\n\nHello world\n\nNext\n");
        assert_eq!(start.caret, 0);
        assert!(start.synthetic);

        let end_text = "Hello\n\nNext\n";
        let parsed_end = parse_markdown(end_text);
        let content_end = parsed_end.blocks[0].editable_content().unwrap();
        let end =
            structural_enter(end_text, &parsed_end, 0, &content_end, content_end.end).unwrap();
        assert_eq!(apply(end_text, &end.tx), "Hello\n\n\n\nNext\n");
        assert_eq!(end.caret, 7);
        assert!(end.synthetic);
    }

    #[test]
    fn structural_enter_preserves_crlf() {
        let text = "Hello world\r\n\r\nNext\r\n";
        let parsed = parse_markdown(text);
        let content = parsed.blocks[0].editable_content().unwrap();
        let out = structural_enter(text, &parsed, 0, &content, 5).unwrap();
        assert_eq!(apply(text, &out.tx), "Hello\r\n\r\n world\r\n\r\nNext\r\n");
        assert_eq!(out.caret, 9);
    }

    #[test]
    fn structural_enter_continues_and_exits_lists() {
        let bullet = "- one\n- two\n";
        let parsed = parse_markdown(bullet);
        let BlockKind::List(list) = &parsed.blocks[0].kind else {
            panic!();
        };
        let content = list.items[0].children[0].editable_content().unwrap();
        let out = structural_enter(bullet, &parsed, 0, &content, content.end).unwrap();
        assert_eq!(apply(bullet, &out.tx), "- one\n- \n- two\n");
        assert_eq!(out.caret, 8);

        let ordered = "1. one\n2. two\n";
        let parsed = parse_markdown(ordered);
        let BlockKind::List(list) = &parsed.blocks[0].kind else {
            panic!();
        };
        let content = list.items[0].children[0].editable_content().unwrap();
        let out = structural_enter(ordered, &parsed, 0, &content, content.end).unwrap();
        assert_eq!(apply(ordered, &out.tx), "1. one\n2. \n2. two\n");

        let task = "- [x] done\n";
        let parsed = parse_markdown(task);
        let BlockKind::List(list) = &parsed.blocks[0].kind else {
            panic!();
        };
        let content = list.items[0].children[0].editable_content().unwrap();
        let out = structural_enter(task, &parsed, 0, &content, content.end).unwrap();
        assert_eq!(apply(task, &out.tx), "- [x] done\n- [ ] \n");

        let exit_mid = "- a\n- \n- b\n";
        let parsed = parse_markdown(exit_mid);
        let BlockKind::List(list) = &parsed.blocks[0].kind else {
            panic!();
        };
        let content = list.items[1].content_start..list.items[1].content_start;
        let out = structural_enter(exit_mid, &parsed, 0, &content, content.start).unwrap();
        assert_eq!(apply(exit_mid, &out.tx), "- a\n\n\n\n- b\n");
        assert_eq!(out.caret, 5);
        assert!(out.synthetic);

        let exit_last = "- a\n- ";
        let parsed = parse_markdown(exit_last);
        let BlockKind::List(list) = &parsed.blocks[0].kind else {
            panic!();
        };
        let content = list.items[1].content_start..list.items[1].content_start;
        let out = structural_enter(exit_last, &parsed, 0, &content, content.start).unwrap();
        assert_eq!(apply(exit_last, &out.tx), "- a\n\n");
        assert_eq!(out.caret, 5);
        assert!(out.synthetic);
    }

    #[test]
    fn structural_enter_replaces_selection_utf8_safe() {
        let text = "Héllo wörld αβγ\n";
        let parsed = parse_markdown(text);
        let content = parsed.blocks[0].editable_content().unwrap();
        let rel_start = text.find("wörld").unwrap();
        let rel_end = rel_start + "wörld".len();
        let sel = content.start + rel_start..content.start + rel_end;
        let out =
            structural_enter_selected(text, &parsed, 0, &content, sel.start, Some(sel.clone()))
                .unwrap();
        assert_eq!(apply(text, &out.tx), "Héllo \n\n αβγ\n");
        assert_eq!(out.caret, content.start + rel_start + 2);
        assert!(!out.synthetic);
        let mut doc = crate::Document::new(text);
        doc.apply(out.tx).unwrap();
        assert_eq!(doc.text(), "Héllo \n\n αβγ\n");
        doc.undo().unwrap();
        assert_eq!(doc.text(), text);

        let bad = content.start + rel_start + 2..content.start + rel_end;
        assert!(
            structural_enter_selected(text, &parsed, 0, &content, bad.start, Some(bad)).is_none()
        );
    }

    #[test]
    fn structural_enter_selection_continues_list() {
        let text = "- one two three\n";
        let parsed = parse_markdown(text);
        let BlockKind::List(list) = &parsed.blocks[0].kind else {
            panic!();
        };
        let content = list.items[0].children[0].editable_content().unwrap();
        let rel_start = text[content.clone()].find("two").unwrap();
        let sel = content.start + rel_start..content.start + rel_start + "two".len();
        let out =
            structural_enter_selected(text, &parsed, 0, &content, sel.start, Some(sel)).unwrap();
        assert_eq!(apply(text, &out.tx), "- one \n-  three\n");
        assert!(!out.synthetic);
    }

    #[test]
    fn structural_enter_is_one_undo_step() {
        let text = "Hello world\n\nNext\n";
        let parsed = parse_markdown(text);
        let content = parsed.blocks[0].editable_content().unwrap();
        let out = structural_enter(text, &parsed, 0, &content, 5).unwrap();
        let mut doc = crate::Document::new(text);
        doc.apply(out.tx).unwrap();
        assert_eq!(doc.text(), "Hello\n\n world\n\nNext\n");
        doc.undo().unwrap();
        assert_eq!(doc.text(), text);
        doc.redo().unwrap();
        assert_eq!(doc.text(), "Hello\n\n world\n\nNext\n");
    }
}
