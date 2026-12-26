//! Targeted, source-preserving editing operations on top of the block model.
//!
//! Every function is pure: it inspects the original text and its parsed block
//! model and returns a [`Transaction`] that splices only the bytes that must
//! change. Untouched Markdown is preserved byte-for-byte.

use std::ops::Range;

use crate::inline::toggle_inline_marker;
use crate::markdown::{Alignment, Block, BlockKind, ListBlock, ParsedDoc, TableBlock, TableRow};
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
                    format!("{new_row}\n"),
                ))
            } else {
                let pos = line_end_including_newline(text, table.delimiter.end);
                if pos >= text.len() && !text.ends_with('\n') {
                    Some(Transaction::replace(
                        "Insert table row",
                        text.len(),
                        text.len(),
                        format!("\n{new_row}"),
                    ))
                } else {
                    Some(Transaction::replace(
                        "Insert table row",
                        pos,
                        pos,
                        format!("{new_row}\n"),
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
                        format!("\n{new_row}"),
                    ))
                } else {
                    Some(Transaction::replace(
                        "Insert table row",
                        pos,
                        pos,
                        format!("{new_row}\n"),
                    ))
                }
            } else {
                let pos = target.range.start;
                Some(Transaction::replace(
                    "Insert table row",
                    pos,
                    pos,
                    format!("{new_row}\n"),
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
    // preceding newline instead.
    if end == text.len() && !text.ends_with('\n') && start > 0 {
        return Some(Transaction::delete("Delete table row", start - 1, end));
    }
    Some(Transaction::delete("Delete table row", start, end))
}

fn raw_cells(text: &str, row: &TableRow, cols: usize) -> Vec<String> {
    let mut out: Vec<String> = row
        .cells
        .iter()
        .map(|c| text[c.content.clone()].to_string())
        .collect();
    out.resize(cols, String::new());
    out
}

/// Rebuild the whole table with a column inserted at `at_col` (0..=cols) or
/// removed.
fn rebuild_table_columns(
    text: &str,
    table: &TableBlock,
    label: &str,
    mutate: impl Fn(&mut Vec<String>, &mut Vec<Alignment>),
) -> Option<Transaction> {
    let cols = table.column_count().max(1);
    let mut alignments = table.alignments.clone();
    alignments.resize(cols, Alignment::None);

    let mut header = raw_cells(text, &table.header, cols);
    mutate(&mut header, &mut alignments);

    let mut lines = Vec::new();
    lines.push(format_table_row(&header));
    lines.push(delimiter_row(&alignments));
    for row in &table.rows {
        let mut cells = raw_cells(text, row, cols);
        let mut dummy = alignments.clone();
        mutate(&mut cells, &mut dummy);
        lines.push(format_table_row(&cells));
    }
    let replacement = lines.join("\n");
    Some(Transaction::replace(
        label,
        table.header.range.start,
        {
            let last = table
                .rows
                .last()
                .map(|r| r.range.end)
                .unwrap_or(table.delimiter.end);
            last
        },
        replacement,
    ))
}

/// Insert an empty column to the left or right of `col`.
pub fn table_insert_column(
    text: &str,
    table: &TableBlock,
    col: usize,
    right: bool,
) -> Option<Transaction> {
    let cols = table.column_count();
    let at = if right { col + 1 } else { col }.min(cols);
    rebuild_table_columns(text, table, "Insert table column", move |cells, aligns| {
        let idx = at.min(cells.len());
        cells.insert(idx, String::new());
        aligns.insert(idx, Alignment::None);
    })
}

/// Delete a column. Returns `None` when it is the only column.
pub fn table_delete_column(text: &str, table: &TableBlock, col: usize) -> Option<Transaction> {
    let cols = table.column_count();
    if cols <= 1 || col >= cols {
        return None;
    }
    rebuild_table_columns(text, table, "Delete table column", move |cells, aligns| {
        if col < cells.len() {
            cells.remove(col);
        }
        if col < aligns.len() {
            aligns.remove(col);
        }
    })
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
    fn heading_level_changes_are_targeted() {
        let text = "Intro\n\n## Title ##\n\nBody\n";
        let parsed = parse_markdown(text);
        let tx = set_heading_level(text, &parsed, 1, Some(4)).unwrap();
        assert_eq!(apply(text, &tx), "Intro\n\n#### Title ##\n\nBody\n");
        let tx = set_heading_level(text, &parsed, 1, None).unwrap();
        assert_eq!(apply(text, &tx), "Intro\n\nTitle\n\nBody\n");
        let tx = set_heading_level(text, &parsed, 0, Some(2)).unwrap();
        assert_eq!(apply(text, &tx), "## Intro\n\n## Title ##\n\nBody\n");
    }

    #[test]
    fn setext_heading_conversion() {
        let text = "Title\n=====\n\nBody\n";
        let parsed = parse_markdown(text);
        let tx = set_heading_level(text, &parsed, 0, Some(3)).unwrap();
        assert_eq!(apply(text, &tx), "### Title\n\nBody\n");
        let tx = set_heading_level(text, &parsed, 0, None).unwrap();
        assert_eq!(apply(text, &tx), "Title\n\nBody\n");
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
    fn task_state_toggles_only_checkbox() {
        let text = "- [ ] todo\n";
        let parsed = parse_markdown(text);
        let BlockKind::List(list) = &parsed.blocks[0].kind else {
            panic!();
        };
        let cb = list.items[0].checkbox.clone().unwrap();
        let tx = set_task_state(text, &cb, true).unwrap();
        assert_eq!(apply(text, &tx), "- [x] todo\n");
        assert!(set_task_state(text, &cb, false).is_none());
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
    fn table_row_operations() {
        let text = "| A | B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_insert_row(text, t, Some(0), true).unwrap();
        assert_eq!(
            apply(text, &tx),
            "| A | B |\n| --- | --- |\n| 1 | 2 |\n|  |  |\n| 3 | 4 |\n"
        );
        let tx = table_insert_row(text, t, None, false).unwrap();
        assert_eq!(
            apply(text, &tx),
            "| A | B |\n| --- | --- |\n|  |  |\n| 1 | 2 |\n| 3 | 4 |\n"
        );
        let tx = table_insert_row(text, t, Some(1), true).unwrap();
        assert_eq!(
            apply(text, &tx),
            "| A | B |\n| --- | --- |\n| 1 | 2 |\n| 3 | 4 |\n|  |  |\n"
        );
        let tx = table_delete_row(text, t, 0).unwrap();
        assert_eq!(apply(text, &tx), "| A | B |\n| --- | --- |\n| 3 | 4 |\n");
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
    fn table_column_operations() {
        let text = "| A | B |\n| :--- | ---: |\n| 1 | 2 |\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_insert_column(text, t, 0, true).unwrap();
        assert_eq!(
            apply(text, &tx),
            "| A |  | B |\n| :--- | --- | ---: |\n| 1 |  | 2 |\n"
        );
        let tx = table_delete_column(text, t, 1).unwrap();
        assert_eq!(apply(text, &tx), "| A |\n| :--- |\n| 1 |\n");
        assert!(table_delete_column(text, t, 0).is_some());
    }

    #[test]
    fn table_alignment_cycle() {
        let text = "| A | B |\n| --- | --- |\n| 1 | 2 |\n";
        let parsed = parse_markdown(text);
        let BlockKind::Table(t) = &parsed.blocks[0].kind else {
            panic!();
        };
        let tx = table_cycle_alignment(text, t, 0).unwrap();
        assert_eq!(apply(text, &tx), "| A | B |\n| :--- | --- |\n| 1 | 2 |\n");
        let tx = table_set_alignment(text, t, 1, Alignment::Center).unwrap();
        assert_eq!(apply(text, &tx), "| A | B |\n| --- | :---: |\n| 1 | 2 |\n");
    }

    #[test]
    fn inline_link_and_image() {
        let text = "see docs here";
        let tx = insert_link(text, &(4..8), "https://example.com", None).unwrap();
        assert_eq!(apply(text, &tx), "see [docs](https://example.com) here");
        let tx = insert_image(text, &(4..4), "pic.png", "A picture").unwrap();
        assert_eq!(apply(text, &tx), "see ![A picture](pic.png)docs here");
    }
}
