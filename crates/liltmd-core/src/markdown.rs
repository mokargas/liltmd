//! Source-preserving Markdown block model built on `comrak`.
//!
//! The model records byte ranges into the original document for every block,
//! list item, table cell and heading so that the editor can perform targeted,
//! source-preserving edits and never needs to re-serialize untouched Markdown.

use std::ops::Range;

use comrak::nodes::{NodeList, NodeValue, Sourcepos, TableAlignment};
use comrak::{parse_document, Arena, Node, Options};

use crate::text::{line_content_range, line_of_offset, line_starts};

/// Inline formatting inside a block is parsed by [`crate::inline`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedDoc {
    pub blocks: Vec<Block>,
    pub outline: Vec<Heading>,
    pub footnote_defs: Vec<FootnoteDef>,
    pub link_refs: Vec<LinkRef>,
    pub frontmatter: Option<FrontMatter>,
    pub source_len: usize,
    /// Byte offset of the start of each line (same as `text::line_starts`).
    pub lines: Vec<usize>,
}

impl Default for ParsedDoc {
    fn default() -> Self {
        Self {
            blocks: Vec::new(),
            outline: Vec::new(),
            footnote_defs: Vec::new(),
            link_refs: Vec::new(),
            frontmatter: None,
            source_len: 0,
            lines: vec![0],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    pub level: u8,
    /// Plain-text heading label (inline markup stripped).
    pub text: String,
    /// Byte range of the whole heading block.
    pub range: Range<usize>,
    /// Byte range of the heading's inline content.
    pub content: Range<usize>,
    /// 0-based line index of the heading's first line.
    pub line: usize,
    /// GitHub-style anchor slug (unique within the document).
    pub anchor: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Full source range owned by the block. At top level this includes list
    /// markers, fences and quote markers, starting at the first line's start
    /// and ending at the last line's content end (excluding its newline).
    pub range: Range<usize>,
    /// 0-based line range: `start..end` (end exclusive).
    pub lines: Range<usize>,
    pub kind: BlockKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph {
        content: Range<usize>,
    },
    Heading {
        level: u8,
        setext: bool,
        marker: Range<usize>,
        content: Range<usize>,
        closing: Option<Range<usize>>,
    },
    CodeBlock(CodeBlock),
    MathBlock {
        content: Range<usize>,
        fence: Range<usize>,
    },
    BlockQuote {
        children: Vec<Block>,
    },
    List(ListBlock),
    Table(TableBlock),
    ThematicBreak,
    HtmlBlock {
        content: Range<usize>,
    },
    FootnoteDef {
        label: String,
        marker: Range<usize>,
        children: Vec<Block>,
    },
    Unknown {
        raw: Range<usize>,
    },
    FrontMatter(FrontMatter),
}

impl Block {
    /// Range of inline-editable content for leaf blocks.
    pub fn editable_content(&self) -> Option<Range<usize>> {
        match &self.kind {
            BlockKind::Paragraph { content } => Some(content.clone()),
            BlockKind::Heading { content, .. } => Some(content.clone()),
            BlockKind::CodeBlock(cb) => Some(cb.content.clone()),
            BlockKind::MathBlock { content, .. } => Some(content.clone()),
            _ => None,
        }
    }

    pub fn is_container(&self) -> bool {
        matches!(
            self.kind,
            BlockKind::BlockQuote { .. }
                | BlockKind::List(_)
                | BlockKind::FootnoteDef { .. }
                | BlockKind::Table(_)
        )
    }

    /// Short human name used by block controls and the slash menu.
    pub fn type_name(&self) -> &'static str {
        match &self.kind {
            BlockKind::Paragraph { .. } => "Paragraph",
            BlockKind::Heading { level, .. } => match level {
                1 => "Heading 1",
                2 => "Heading 2",
                3 => "Heading 3",
                4 => "Heading 4",
                5 => "Heading 5",
                _ => "Heading 6",
            },
            BlockKind::CodeBlock(_) => "Code block",
            BlockKind::MathBlock { .. } => "Math block",
            BlockKind::BlockQuote { .. } => "Quote",
            BlockKind::List(list) => {
                if list.items.iter().any(|i| i.task.is_some()) {
                    "Task list"
                } else if list.ordered {
                    "Numbered list"
                } else {
                    "Bullet list"
                }
            }
            BlockKind::Table(_) => "Table",
            BlockKind::ThematicBreak => "Divider",
            BlockKind::HtmlBlock { .. } => "HTML",
            BlockKind::FootnoteDef { .. } => "Footnote",
            BlockKind::Unknown { .. } => "Markdown",
            BlockKind::FrontMatter(_) => "Front matter",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    pub fenced: bool,
    /// Language/info string (trimmed, e.g. `rust` or `mermaid`).
    pub info: String,
    /// Byte range of the info string on the opening fence line.
    pub info_range: Option<Range<usize>>,
    /// Byte range of the opening fence line (fenced blocks only).
    pub fence: Option<Range<usize>>,
    /// Byte range of the raw code content between the fences.
    pub content: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListBlock {
    pub ordered: bool,
    pub start: u32,
    pub tight: bool,
    pub bullet: Option<char>,
    pub delimiter: Option<char>,
    pub items: Vec<ListItem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub range: Range<usize>,
    pub lines: Range<usize>,
    /// Range from line start through the marker and following spaces
    /// (including a task checkbox when present).
    pub marker: Range<usize>,
    /// Byte offset where the item's inline content begins.
    pub content_start: usize,
    pub task: Option<bool>,
    pub checkbox: Option<Range<usize>>,
    pub children: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    None,
    Left,
    Center,
    Right,
}

impl Alignment {
    pub fn marker(self) -> &'static str {
        match self {
            Alignment::None => "---",
            Alignment::Left => ":---",
            Alignment::Center => ":---:",
            Alignment::Right => "---:",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Alignment::None => "Default",
            Alignment::Left => "Left",
            Alignment::Center => "Center",
            Alignment::Right => "Right",
        }
    }

    pub fn cycle(self) -> Self {
        match self {
            Alignment::None => Alignment::Left,
            Alignment::Left => Alignment::Center,
            Alignment::Center => Alignment::Right,
            Alignment::Right => Alignment::None,
        }
    }

    pub fn from_comrak(a: TableAlignment) -> Self {
        match a {
            TableAlignment::None => Alignment::None,
            TableAlignment::Left => Alignment::Left,
            TableAlignment::Center => Alignment::Center,
            TableAlignment::Right => Alignment::Right,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableBlock {
    pub alignments: Vec<Alignment>,
    pub header: TableRow,
    /// Byte range of the delimiter row (`|---|---|`).
    pub delimiter: Range<usize>,
    pub rows: Vec<TableRow>,
}

impl TableBlock {
    pub fn column_count(&self) -> usize {
        self.alignments
            .len()
            .max(self.header.cells.len())
            .max(self.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// Range of the whole row line.
    pub range: Range<usize>,
    pub cells: Vec<TableCell>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCell {
    /// Content range inside the cell, with surrounding spaces trimmed.
    pub content: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMatter {
    /// `yaml`, `toml`, `json` or `unknown`.
    pub format: String,
    /// Full block range including both delimiter lines.
    pub range: Range<usize>,
    /// Content between the delimiter lines.
    pub content: Range<usize>,
    pub entries: Vec<FrontMatterEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMatterEntry {
    pub key: String,
    pub value: String,
    pub key_range: Range<usize>,
    pub value_range: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FootnoteDef {
    pub label: String,
    pub block_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRef {
    pub label: String,
    pub url: String,
    pub title: String,
}

/// Comrak options used for the block model: CommonMark + GitHub Flavored
/// Markdown + footnotes, math, frontmatter and task lists.
pub fn comrak_options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.autolink = true;
    options.extension.tasklist = true;
    options.extension.footnotes = true;
    options.extension.front_matter_delimiter = Some("---".to_string());
    options.extension.math_dollars = true;
    options.extension.math_dollars_block = true;
    options.parse.leave_footnote_definitions = true;
    options.parse.leave_link_reference_definitions = true;
    options
}

/// Parse `text` into the source-preserving block model.
pub fn parse_markdown(text: &str) -> ParsedDoc {
    let starts = line_starts(text);
    let options = comrak_options();
    let arena = Arena::new();
    let root = parse_document(&arena, text, &options);
    let ctx = Ctx {
        text,
        starts: &starts,
    };

    let mut doc = ParsedDoc {
        blocks: Vec::new(),
        outline: Vec::new(),
        footnote_defs: Vec::new(),
        link_refs: Vec::new(),
        frontmatter: None,
        source_len: text.len(),
        lines: starts.clone(),
    };

    for node in root.children() {
        if let Some(block) = ctx.build_block(node, &mut doc, true) {
            if let BlockKind::FootnoteDef { .. } = &block.kind {
                // registered inside build_block
            }
            doc.blocks.push(block);
        }
    }

    // Outline + link reference definitions come from a single pass over the
    // comrak AST so they include nested headings too.
    let mut slug_counts = std::collections::HashMap::<String, usize>::new();
    collect_outline(&root, text, &starts, &mut doc.outline, &mut slug_counts);
    collect_link_refs(&root, &mut doc.link_refs);
    if let Some(fm) = &doc.frontmatter {
        doc.frontmatter = Some(fm.clone());
    }
    doc
}

/// Apply a conservative incremental update to a previous parse.
///
/// This returns a document equivalent to [`parse_markdown`] on `new_text` after
/// a single simple edit. The fast path reuses `previous` when the change is
/// confined to one top-level paragraph, appends a plain paragraph at EOF after
/// a blank line, or edits the content of a closed top-level fenced code block
/// and that block still parses identically on its own. All other edits fall
/// back to a full parse.
pub fn parse_markdown_incremental(
    previous: &ParsedDoc,
    previous_text: &str,
    new_text: &str,
) -> ParsedDoc {
    if previous.source_len == previous_text.len() && previous_text == new_text {
        return previous.clone();
    }
    incremental_fast_path(previous, previous_text, new_text)
        .unwrap_or_else(|| parse_markdown(new_text))
}

struct EditSpan {
    old: Range<usize>,
    new: Range<usize>,
}

fn incremental_fast_path(
    previous: &ParsedDoc,
    previous_text: &str,
    new_text: &str,
) -> Option<ParsedDoc> {
    if previous.source_len != previous_text.len() || previous.lines.first().copied() != Some(0) {
        return None;
    }
    if previous_text == new_text {
        return Some(previous.clone());
    }
    let span = changed_span(previous_text, new_text)?;
    if let Some(doc) = update_fenced_code(previous, new_text, &span) {
        return Some(doc);
    }
    let old_changed = &previous_text[span.old.clone()];
    let new_changed = &new_text[span.new.clone()];
    if has_line_break(old_changed) || has_line_break(new_changed) {
        return None;
    }
    if span.old.is_empty() && span.old.start == previous_text.len() {
        if let Some(doc) = try_eof_append(previous, previous_text, new_text, &span) {
            return Some(doc);
        }
    }
    update_paragraph(previous, previous_text, new_text, &span)
}

fn has_line_break(text: &str) -> bool {
    text.bytes().any(|b| b == b'\n' || b == b'\r')
}

fn leading_whitespace(text: &str) -> &str {
    let bytes = text.as_bytes();
    let mut end = 0;
    while end < bytes.len() && (bytes[end] == b' ' || bytes[end] == b'\t') {
        end += 1;
    }
    &text[..end]
}

fn changed_span(old: &str, new: &str) -> Option<EditSpan> {
    let old_bytes = old.as_bytes();
    let new_bytes = new.as_bytes();
    let mut prefix = old_bytes
        .iter()
        .zip(new_bytes)
        .take_while(|(a, b)| a == b)
        .count();
    while prefix > 0 && (!old.is_char_boundary(prefix) || !new.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let old_rest = &old_bytes[prefix..];
    let new_rest = &new_bytes[prefix..];
    let mut suffix = old_rest
        .iter()
        .rev()
        .zip(new_rest.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while suffix > 0
        && (!old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix))
    {
        suffix -= 1;
    }
    let old_end = old.len() - suffix;
    let new_end = new.len() - suffix;
    if prefix > old_end || prefix > new_end {
        return None;
    }
    Some(EditSpan {
        old: prefix..old_end,
        new: prefix..new_end,
    })
}

fn update_fenced_code(previous: &ParsedDoc, new_text: &str, span: &EditSpan) -> Option<ParsedDoc> {
    if span.new.start != span.old.start {
        return None;
    }
    let idx = previous.top_level_index_at(span.old.start)?;
    let block = &previous.blocks[idx];
    let BlockKind::CodeBlock(cb) = &block.kind else {
        return None;
    };
    if !cb.fenced || cb.content.start > cb.content.end || cb.content.end >= block.range.end {
        // Only closed fenced blocks are safe: an unclosed fence extends to EOF
        // and any edit can change how much of the tail is structural.
        return None;
    }
    if span.old.start < cb.content.start || span.old.end > cb.content.end {
        // The edit must not touch the opening fence/info line or the closing
        // fence line.
        return None;
    }
    let fence = cb.fence.as_ref()?;
    if fence.start != block.range.start || fence.end > cb.content.start {
        return None;
    }
    if let Some(info) = &cb.info_range {
        if info.start < fence.start || info.end > fence.end {
            return None;
        }
    }
    let base = block.range.start;
    let delta = span.new.len() as isize - span.old.len() as isize;
    let new_slice = new_text.get(base..add_delta(block.range.end, delta))?;
    let local = parse_markdown(new_slice);
    if local.frontmatter.is_some()
        || !local.outline.is_empty()
        || !local.link_refs.is_empty()
        || !local.footnote_defs.is_empty()
        || local.blocks.len() != 1
    {
        return None;
    }
    let local_block = &local.blocks[0];
    if local_block.lines.start != 0 || local_block.range != (0..new_slice.len()) {
        return None;
    }
    let BlockKind::CodeBlock(local_cb) = &local_block.kind else {
        return None;
    };
    if !local_cb.fenced || local_cb.content.end >= local_block.range.end {
        return None;
    }
    let old_lines = block.lines.end - block.lines.start;
    let local_lines = local_block.lines.end - local_block.lines.start;
    let line_delta = local_lines as isize - old_lines as isize;
    let expected = Block {
        range: base..add_delta(block.range.end, delta),
        lines: block.lines.start..add_delta(block.lines.end, line_delta),
        kind: BlockKind::CodeBlock(CodeBlock {
            fenced: true,
            info: cb.info.clone(),
            info_range: cb.info_range.clone(),
            fence: cb.fence.clone(),
            content: cb.content.start..add_delta(cb.content.end, delta),
        }),
    };
    let mut new_block = local_block.clone();
    translate_block_offsets(&mut new_block, base);
    shift_block_lines(&mut new_block, block.lines.start);
    if new_block != expected {
        // Structural changes (a new closing fence, a lost fence, changed
        // indentation/info, etc.) fall back to a full parse.
        return None;
    }

    let lines = splice_line_starts(&previous.lines, span, new_text)?;
    let boundary = block.range.end;
    let mut doc = previous.clone();
    doc.source_len = new_text.len();
    doc.lines = lines;
    for (j, b) in doc.blocks.iter_mut().enumerate() {
        if j == idx {
            continue;
        }
        if b.range.start >= boundary {
            shift_block_offsets(b, boundary, delta);
            shift_block_lines_signed(b, line_delta);
        }
    }
    for heading in &mut doc.outline {
        if heading.range.start >= boundary {
            shift_range(&mut heading.range, boundary, delta);
            shift_range(&mut heading.content, boundary, delta);
            heading.line = add_delta(heading.line, line_delta);
        }
    }
    if let Some(fm) = &mut doc.frontmatter {
        shift_frontmatter(fm, boundary, delta);
    }
    doc.blocks[idx] = new_block;
    Some(doc)
}

fn splice_line_starts(previous: &[usize], span: &EditSpan, new_text: &str) -> Option<Vec<usize>> {
    if span.new.start != span.old.start {
        return None;
    }
    let old_start = span.old.start;
    let old_end = span.old.end;
    if old_start > old_end || span.new.end > new_text.len() {
        return None;
    }
    let delta = span.new.end as isize - span.old.end as isize;
    let mut starts = Vec::with_capacity(previous.len());
    for &start in previous {
        if start <= old_start {
            starts.push(start);
        }
    }
    let new_changed = &new_text[span.new.clone()];
    for (i, b) in new_changed.bytes().enumerate() {
        if b == b'\n' {
            starts.push(span.new.start + i + 1);
        }
    }
    for &start in previous {
        if start > old_end {
            let shifted = add_delta(start, delta);
            if shifted <= new_text.len() {
                starts.push(shifted);
            }
        }
    }
    if starts.first().copied() != Some(0)
        || starts
            .last()
            .copied()
            .is_none_or(|end| end > new_text.len())
        || starts.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return None;
    }
    Some(starts)
}

fn update_paragraph(
    previous: &ParsedDoc,
    previous_text: &str,
    new_text: &str,
    span: &EditSpan,
) -> Option<ParsedDoc> {
    let idx = previous.top_level_index_at(span.old.start)?;
    let block = &previous.blocks[idx];
    if !matches!(block.kind, BlockKind::Paragraph { .. }) {
        return None;
    }
    if span.old.start < block.range.start || span.old.end > block.range.end {
        return None;
    }
    let base = block.range.start;
    let old_slice = &previous_text[block.range.clone()];
    let rel_start = span.old.start - base;
    let rel_end = span.old.end - base;
    let new_changed = &new_text[span.new.clone()];
    let mut new_slice =
        String::with_capacity(old_slice.len() - (rel_end - rel_start) + new_changed.len());
    new_slice.push_str(&old_slice[..rel_start]);
    new_slice.push_str(new_changed);
    new_slice.push_str(&old_slice[rel_end..]);
    if new_slice.is_empty() {
        return None;
    }
    if leading_whitespace(old_slice) != leading_whitespace(&new_slice) {
        return None;
    }
    if base == 0 {
        let first_line = new_slice.split(['\n', '\r']).next().unwrap_or("");
        if first_line.trim_start().starts_with("---") {
            return None;
        }
    }
    let local = parse_markdown(&new_slice);
    if local.frontmatter.is_some()
        || !local.outline.is_empty()
        || !local.link_refs.is_empty()
        || !local.footnote_defs.is_empty()
        || local.blocks.len() != 1
    {
        return None;
    }
    let expected_lines = block.lines.end - block.lines.start;
    let local_block = &local.blocks[0];
    if !matches!(local_block.kind, BlockKind::Paragraph { .. })
        || local_block.range != (0..new_slice.len())
        || local_block.lines != (0..expected_lines)
    {
        return None;
    }
    let delta = new_changed.len() as isize - (span.old.end - span.old.start) as isize;
    let mut doc = previous.clone();
    doc.source_len = new_text.len();
    if delta != 0 {
        for start in &mut doc.lines {
            if *start > span.old.start {
                *start = add_delta(*start, delta);
            }
        }
        let boundary = block.range.end;
        for (j, b) in doc.blocks.iter_mut().enumerate() {
            if j != idx {
                shift_block_offsets(b, boundary, delta);
            }
        }
        for heading in &mut doc.outline {
            shift_range(&mut heading.range, boundary, delta);
            shift_range(&mut heading.content, boundary, delta);
        }
        if let Some(fm) = &mut doc.frontmatter {
            shift_frontmatter(fm, boundary, delta);
        }
    }
    let mut new_block = local.blocks.into_iter().next()?;
    translate_block_offsets(&mut new_block, base);
    shift_block_lines(&mut new_block, block.lines.start);
    doc.blocks[idx] = new_block;
    Some(doc)
}

fn try_eof_append(
    previous: &ParsedDoc,
    previous_text: &str,
    new_text: &str,
    span: &EditSpan,
) -> Option<ParsedDoc> {
    let added = &new_text[span.new.clone()];
    if added.is_empty() || has_line_break(added) {
        return None;
    }
    if previous.blocks.is_empty() || previous.lines.len() < 2 {
        return None;
    }
    let last_line = previous.lines.len() - 1;
    if previous.lines[last_line] != previous_text.len() {
        // The document does not end with a newline; the regular paragraph
        // edit path extends the last line when it ends in a paragraph.
        return None;
    }
    let prev_line = line_content_range(previous_text, &previous.lines, last_line - 1);
    if !previous_text[prev_line].trim().is_empty() {
        return try_eof_continue_paragraph(previous, previous_text, new_text, span, last_line);
    }
    let last_block = previous.blocks.last()?;
    if !eof_append_safe_after(last_block, previous_text.len()) {
        return None;
    }
    let local = parse_markdown(added);
    if local.frontmatter.is_some()
        || !local.outline.is_empty()
        || !local.link_refs.is_empty()
        || !local.footnote_defs.is_empty()
        || local.blocks.len() != 1
    {
        return None;
    }
    let local_block = &local.blocks[0];
    if !matches!(local_block.kind, BlockKind::Paragraph { .. })
        || local_block.range != (0..added.len())
        || local_block.lines != (0..1)
    {
        return None;
    }
    let mut doc = previous.clone();
    doc.source_len = new_text.len();
    let mut new_block = local.blocks.into_iter().next()?;
    translate_block_offsets(&mut new_block, span.new.start);
    shift_block_lines(&mut new_block, last_line);
    doc.blocks.push(new_block);
    Some(doc)
}

fn try_eof_continue_paragraph(
    previous: &ParsedDoc,
    previous_text: &str,
    new_text: &str,
    span: &EditSpan,
    last_line: usize,
) -> Option<ParsedDoc> {
    let added = &new_text[span.new.clone()];
    let block_idx = previous.blocks.len().checked_sub(1)?;
    let block = &previous.blocks[block_idx];
    if !matches!(block.kind, BlockKind::Paragraph { .. }) {
        return None;
    }
    let content_line = last_line.checked_sub(1)?;
    if block.lines.end != last_line || block.lines.end <= block.lines.start {
        return None;
    }
    let line_range = line_content_range(previous_text, &previous.lines, content_line);
    if block.range.end != line_range.end {
        return None;
    }
    let eol = &previous_text[block.range.end..previous_text.len()];
    if eol != "\n" && eol != "\r\n" {
        return None;
    }
    let base = block.range.start;
    let old_slice = &previous_text[block.range.clone()];
    let mut new_slice = String::with_capacity(old_slice.len() + eol.len() + added.len());
    new_slice.push_str(old_slice);
    new_slice.push_str(eol);
    new_slice.push_str(added);
    let local = parse_markdown(&new_slice);
    if local.frontmatter.is_some()
        || !local.outline.is_empty()
        || !local.link_refs.is_empty()
        || !local.footnote_defs.is_empty()
        || local.blocks.len() != 1
    {
        return None;
    }
    let expected_lines = (block.lines.end - block.lines.start) + 1;
    let local_block = &local.blocks[0];
    if !matches!(local_block.kind, BlockKind::Paragraph { .. })
        || local_block.range != (0..new_slice.len())
        || local_block.lines != (0..expected_lines)
    {
        return None;
    }
    let mut doc = previous.clone();
    doc.source_len = new_text.len();
    let mut new_block = local.blocks.into_iter().next()?;
    translate_block_offsets(&mut new_block, base);
    shift_block_lines(&mut new_block, block.lines.start);
    doc.blocks[block_idx] = new_block;
    Some(doc)
}

fn eof_append_safe_after(block: &Block, text_len: usize) -> bool {
    if block.range.end >= text_len {
        return false;
    }
    match &block.kind {
        BlockKind::Paragraph { .. }
        | BlockKind::Heading { .. }
        | BlockKind::ThematicBreak
        | BlockKind::Table(_)
        | BlockKind::FrontMatter(_) => true,
        BlockKind::CodeBlock(cb) => cb.content.end < text_len,
        BlockKind::MathBlock { content, .. } => content.end < text_len,
        _ => false,
    }
}

fn add_delta(value: usize, delta: isize) -> usize {
    if delta >= 0 {
        value + delta as usize
    } else {
        value - (-delta) as usize
    }
}

fn shift_offset(offset: &mut usize, boundary: usize, delta: isize) {
    if *offset >= boundary {
        *offset = add_delta(*offset, delta);
    }
}

fn shift_range(range: &mut Range<usize>, boundary: usize, delta: isize) {
    shift_offset(&mut range.start, boundary, delta);
    shift_offset(&mut range.end, boundary, delta);
}

fn shift_table_row(row: &mut TableRow, boundary: usize, delta: isize) {
    shift_range(&mut row.range, boundary, delta);
    for cell in &mut row.cells {
        shift_range(&mut cell.content, boundary, delta);
    }
}

fn shift_frontmatter(fm: &mut FrontMatter, boundary: usize, delta: isize) {
    shift_range(&mut fm.range, boundary, delta);
    shift_range(&mut fm.content, boundary, delta);
    for entry in &mut fm.entries {
        shift_range(&mut entry.key_range, boundary, delta);
        shift_range(&mut entry.value_range, boundary, delta);
    }
}

fn shift_block_offsets(block: &mut Block, boundary: usize, delta: isize) {
    shift_range(&mut block.range, boundary, delta);
    match &mut block.kind {
        BlockKind::Paragraph { content } => shift_range(content, boundary, delta),
        BlockKind::Heading {
            marker,
            content,
            closing,
            ..
        } => {
            shift_range(marker, boundary, delta);
            shift_range(content, boundary, delta);
            if let Some(closing) = closing {
                shift_range(closing, boundary, delta);
            }
        }
        BlockKind::CodeBlock(cb) => {
            if let Some(info) = &mut cb.info_range {
                shift_range(info, boundary, delta);
            }
            if let Some(fence) = &mut cb.fence {
                shift_range(fence, boundary, delta);
            }
            shift_range(&mut cb.content, boundary, delta);
        }
        BlockKind::MathBlock { content, fence } => {
            shift_range(content, boundary, delta);
            shift_range(fence, boundary, delta);
        }
        BlockKind::BlockQuote { children } => {
            for child in children {
                shift_block_offsets(child, boundary, delta);
            }
        }
        BlockKind::List(list) => {
            for item in &mut list.items {
                shift_range(&mut item.range, boundary, delta);
                shift_range(&mut item.marker, boundary, delta);
                shift_offset(&mut item.content_start, boundary, delta);
                if let Some(checkbox) = &mut item.checkbox {
                    shift_range(checkbox, boundary, delta);
                }
                for child in &mut item.children {
                    shift_block_offsets(child, boundary, delta);
                }
            }
        }
        BlockKind::Table(table) => {
            shift_table_row(&mut table.header, boundary, delta);
            shift_range(&mut table.delimiter, boundary, delta);
            for row in &mut table.rows {
                shift_table_row(row, boundary, delta);
            }
        }
        BlockKind::ThematicBreak => {}
        BlockKind::HtmlBlock { content } => shift_range(content, boundary, delta),
        BlockKind::FootnoteDef {
            marker, children, ..
        } => {
            shift_range(marker, boundary, delta);
            for child in children {
                shift_block_offsets(child, boundary, delta);
            }
        }
        BlockKind::Unknown { raw } => shift_range(raw, boundary, delta),
        BlockKind::FrontMatter(fm) => shift_frontmatter(fm, boundary, delta),
    }
}

fn translate_block_offsets(block: &mut Block, base: usize) {
    shift_block_offsets(block, 0, base as isize);
}

fn shift_block_lines_signed(block: &mut Block, delta: isize) {
    if delta == 0 {
        return;
    }
    block.lines.start = add_delta(block.lines.start, delta);
    block.lines.end = add_delta(block.lines.end, delta);
    match &mut block.kind {
        BlockKind::BlockQuote { children } => {
            for child in children {
                shift_block_lines_signed(child, delta);
            }
        }
        BlockKind::List(list) => {
            for item in &mut list.items {
                item.lines.start = add_delta(item.lines.start, delta);
                item.lines.end = add_delta(item.lines.end, delta);
                for child in &mut item.children {
                    shift_block_lines_signed(child, delta);
                }
            }
        }
        BlockKind::FootnoteDef { children, .. } => {
            for child in children {
                shift_block_lines_signed(child, delta);
            }
        }
        _ => {}
    }
}

fn shift_block_lines(block: &mut Block, offset: usize) {
    block.lines.start += offset;
    block.lines.end += offset;
    match &mut block.kind {
        BlockKind::BlockQuote { children } => {
            for child in children {
                shift_block_lines(child, offset);
            }
        }
        BlockKind::List(list) => {
            for item in &mut list.items {
                item.lines.start += offset;
                item.lines.end += offset;
                for child in &mut item.children {
                    shift_block_lines(child, offset);
                }
            }
        }
        BlockKind::FootnoteDef { children, .. } => {
            for child in children {
                shift_block_lines(child, offset);
            }
        }
        _ => {}
    }
}

struct Ctx<'a> {
    text: &'a str,
    starts: &'a [usize],
}

impl<'a> Ctx<'a> {
    fn line_content(&self, line: usize) -> &'a str {
        let r = line_content_range(self.text, self.starts, line);
        &self.text[r]
    }

    fn line_content_end(&self, line: usize) -> usize {
        line_content_range(self.text, self.starts, line).end
    }

    /// Convert an inclusive comrak source position to a byte range.
    fn pos_range(&self, sp: Sourcepos) -> Range<usize> {
        let s_line = sp.start.line.saturating_sub(1);
        let e_line = sp.end.line.saturating_sub(1);
        let start = self.starts.get(s_line).copied().unwrap_or(self.text.len())
            + sp.start.column.saturating_sub(1);
        let end = self.starts.get(e_line).copied().unwrap_or(self.text.len()) + sp.end.column;
        let start = start.min(self.text.len());
        let end = end.min(self.text.len()).max(start);
        start..end
    }

    fn lines_of(&self, sp: Sourcepos) -> Range<usize> {
        let s = sp.start.line.saturating_sub(1);
        let e = sp.end.line.saturating_sub(1);
        s..e + 1
    }

    /// Whole-line range: first line start .. last line content end.
    fn whole_lines(&self, lines: &Range<usize>) -> Range<usize> {
        if lines.start >= lines.end {
            let at = self
                .starts
                .get(lines.start)
                .copied()
                .unwrap_or(self.text.len());
            return at..at;
        }
        let start = self
            .starts
            .get(lines.start)
            .copied()
            .unwrap_or(self.text.len());
        let end = self.line_content_end(lines.end - 1);
        start..end
    }

    fn build_block(&self, node: Node, doc: &mut ParsedDoc, top_level: bool) -> Option<Block> {
        let data = node.data();
        let sp = data.sourcepos;
        let lines = self.lines_of(sp);
        let pos = self.pos_range(sp);
        let range = if top_level {
            self.whole_lines(&lines)
        } else {
            pos.clone()
        };
        let kind = match &data.value {
            NodeValue::Paragraph => BlockKind::Paragraph {
                content: pos.clone(),
            },
            NodeValue::Heading(h) => self.heading_kind(h.level, h.setext, &lines, &pos),
            NodeValue::CodeBlock(cb) => {
                if cb.fenced {
                    let open_line = lines.start;
                    let fence_line_range = self.line_content_range_of(open_line);
                    let info_range = if cb.info.is_empty() {
                        None
                    } else {
                        let line = self.line_content(open_line);
                        line.find(&cb.info).map(|i| {
                            let s = self.starts[open_line] + i;
                            s..s + cb.info.len()
                        })
                    };
                    let content_start = self
                        .starts
                        .get(open_line + 1)
                        .copied()
                        .unwrap_or(self.text.len());
                    let content_end = if cb.closed {
                        // Closing fence starts on the last line of the block.
                        self.starts
                            .get(lines.end.saturating_sub(1))
                            .copied()
                            .unwrap_or(self.text.len())
                    } else {
                        self.text.len()
                    };
                    let content_end = content_end.max(content_start);
                    BlockKind::CodeBlock(CodeBlock {
                        fenced: true,
                        info: cb.info.trim().to_string(),
                        info_range,
                        fence: Some(fence_line_range),
                        content: content_start..content_end,
                    })
                } else {
                    BlockKind::CodeBlock(CodeBlock {
                        fenced: false,
                        info: cb.info.trim().to_string(),
                        info_range: None,
                        fence: None,
                        content: pos.clone(),
                    })
                }
            }
            NodeValue::MathBlock(mb) => {
                let open_line = lines.start;
                let fence = self.line_content_range_of(open_line);
                let content_start = self
                    .starts
                    .get(open_line + 1)
                    .copied()
                    .unwrap_or(self.text.len());
                let content_end = if mb.closed {
                    self.starts
                        .get(lines.end.saturating_sub(1))
                        .copied()
                        .unwrap_or(self.text.len())
                } else {
                    self.text.len()
                };
                BlockKind::MathBlock {
                    content: content_start..content_end.max(content_start),
                    fence,
                }
            }
            NodeValue::BlockQuote => BlockKind::BlockQuote {
                children: self.build_children(node, doc),
            },
            NodeValue::List(list) => BlockKind::List(self.build_list(node, list, doc)),
            NodeValue::Table(table) => {
                BlockKind::Table(self.build_table(&lines, &table.alignments))
            }
            NodeValue::ThematicBreak(_) => BlockKind::ThematicBreak,
            // Link reference definitions are metadata (collected into
            // `ParsedDoc::link_refs`), not rendered blocks.
            NodeValue::LinkReferenceDefinition(_) => return None,
            NodeValue::HtmlBlock(_) => BlockKind::HtmlBlock {
                content: pos.clone(),
            },
            NodeValue::FootnoteDefinition(fd) => {
                let start_line = lines.start;
                let line = self.line_content(start_line);
                let marker_end_in_line = footnote_marker_end(line);
                let marker = self.starts[start_line]..self.starts[start_line] + marker_end_in_line;
                let children = self.build_children(node, doc);
                let block = Block {
                    range: range.clone(),
                    lines: lines.clone(),
                    kind: BlockKind::FootnoteDef {
                        label: fd.name.clone(),
                        marker,
                        children,
                    },
                };
                let block_index = doc.blocks.len();
                doc.footnote_defs.push(FootnoteDef {
                    label: fd.name.clone(),
                    block_index,
                });
                return Some(block);
            }
            NodeValue::FrontMatter(literal) => {
                let fm = self.build_frontmatter(&lines, literal);
                doc.frontmatter = Some(fm.clone());
                return Some(Block {
                    range: range.clone(),
                    lines: lines.clone(),
                    kind: BlockKind::FrontMatter(fm),
                });
            }
            other => {
                let _ = other;
                return Some(Block {
                    range: range.clone(),
                    lines: lines.clone(),
                    kind: BlockKind::Unknown { raw: range },
                });
            }
        };
        Some(Block { range, lines, kind })
    }

    fn line_content_range_of(&self, line: usize) -> Range<usize> {
        line_content_range(self.text, self.starts, line)
    }

    fn build_children(&self, node: Node, doc: &mut ParsedDoc) -> Vec<Block> {
        let mut out = Vec::new();
        for child in node.children() {
            if let Some(block) = self.build_block(child, doc, false) {
                out.push(block);
            }
        }
        out
    }

    fn heading_kind(
        &self,
        level: u8,
        setext: bool,
        lines: &Range<usize>,
        pos: &Range<usize>,
    ) -> BlockKind {
        if setext {
            let first = lines.start;
            let underline_line = lines.end.saturating_sub(1).max(first);
            let content_start = self.starts.get(first).copied().unwrap_or(0);
            let content_end = if underline_line > first {
                self.line_content_end(underline_line - 1)
            } else {
                pos.end
            };
            let marker = self.line_content_range_of(underline_line);
            BlockKind::Heading {
                level,
                setext: true,
                marker,
                content: content_start..content_end.max(content_start),
                closing: None,
            }
        } else {
            let line = lines.start;
            let line_start = self.starts.get(line).copied().unwrap_or(0);
            let line_end = self.line_content_end(line);
            let raw = &self.text[line_start..line_end];
            let bytes = raw.as_bytes();
            let mut i = 0usize;
            while i < bytes.len() && bytes[i] == b' ' && i < 3 {
                i += 1;
            }
            let hashes_start = i;
            while i < bytes.len() && bytes[i] == b'#' {
                i += 1;
            }
            let hashes_end = i;
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            let content_start = line_start + i.min(raw.len());
            let mut content_end = line_end;
            // Strip trailing whitespace.
            while content_end > content_start
                && matches!(self.text.as_bytes()[content_end - 1], b' ' | b'\t')
            {
                content_end -= 1;
            }
            let mut closing = None;
            // Optional closing sequence: spaces + one or more '#' at the end.
            if content_end > content_start && self.text.as_bytes()[content_end - 1] == b'#' {
                let mut j = content_end;
                while j > content_start && self.text.as_bytes()[j - 1] == b'#' {
                    j -= 1;
                }
                let before_hashes = j;
                let mut k = before_hashes;
                while k > content_start && matches!(self.text.as_bytes()[k - 1], b' ' | b'\t') {
                    k -= 1;
                }
                if k < before_hashes || before_hashes == content_start {
                    // Valid closing sequence only when preceded by whitespace or empty content.
                    if k < before_hashes {
                        closing = Some(k..content_end);
                        content_end = k;
                        while content_end > content_start
                            && matches!(self.text.as_bytes()[content_end - 1], b' ' | b'\t')
                        {
                            content_end -= 1;
                        }
                    } else if before_hashes == content_start {
                        // Line consists only of hashes after the opening run: content empty.
                        content_end = content_start;
                    }
                }
            }
            let _ = hashes_start;
            let _ = hashes_end;
            BlockKind::Heading {
                level,
                setext: false,
                marker: line_start..content_start,
                content: content_start..content_end.max(content_start),
                closing,
            }
        }
    }

    fn build_list(&self, node: Node, list: &NodeList, doc: &mut ParsedDoc) -> ListBlock {
        let mut items = Vec::new();
        for child in node.children() {
            let data = child.data();
            let sp = data.sourcepos;
            let lines = self.lines_of(sp);
            let item_range = self.whole_lines(&lines);
            let start_line = lines.start;
            let line_start = self.starts.get(start_line).copied().unwrap_or(0);
            let line = self.line_content(start_line);
            let bytes = line.as_bytes();
            let mut i = 0usize;
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') && i < 12 {
                i += 1;
            }
            // Marker token.
            if list.list_type == comrak::nodes::ListType::Bullet {
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i < bytes.len() && (bytes[i] == b'.' || bytes[i] == b')') {
                    i += 1;
                }
            }
            let after_marker = i;
            while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                i += 1;
            }
            // Task checkbox.
            let (task, checkbox) = match &data.value {
                NodeValue::TaskItem(ti) => {
                    let checked = matches!(ti.symbol, Some('x') | Some('X'));
                    let mut cb_start = after_marker;
                    while cb_start < bytes.len()
                        && (bytes[cb_start] == b' ' || bytes[cb_start] == b'\t')
                    {
                        cb_start += 1;
                    }
                    let cb_end = (cb_start + 3).min(line.len());
                    let cb_range = (line_start + cb_start)..(line_start + cb_end);
                    i = cb_end;
                    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
                        i += 1;
                    }
                    (Some(checked), Some(cb_range))
                }
                _ => (None, None),
            };
            let content_start = line_start + i.min(line.len());
            let marker = line_start..content_start;
            let children = self.build_children(child, doc);
            items.push(ListItem {
                range: item_range,
                lines,
                marker,
                content_start,
                task,
                checkbox,
                children,
            });
        }
        ListBlock {
            ordered: list.list_type == comrak::nodes::ListType::Ordered,
            start: list.start as u32,
            tight: list.tight,
            bullet: if list.list_type == comrak::nodes::ListType::Bullet {
                Some(list.bullet_char as char)
            } else {
                None
            },
            delimiter: if list.list_type == comrak::nodes::ListType::Ordered {
                Some(match list.delimiter {
                    comrak::nodes::ListDelimType::Paren => ')',
                    _ => '.',
                })
            } else {
                None
            },
            items,
        }
    }

    fn build_table(&self, lines: &Range<usize>, alignments: &[TableAlignment]) -> TableBlock {
        let mut line_iter = lines.clone();
        let header_line = line_iter.next().unwrap_or(0);
        let delimiter_line = line_iter.next().unwrap_or(header_line);
        let header = TableRow {
            range: self.line_content_range_of(header_line),
            cells: split_table_cells(self.text, &self.line_content_range_of(header_line)),
        };
        let delimiter = self.line_content_range_of(delimiter_line);
        let mut rows = Vec::new();
        for line in line_iter {
            let r = self.line_content_range_of(line);
            rows.push(TableRow {
                range: r.clone(),
                cells: split_table_cells(self.text, &r),
            });
        }
        TableBlock {
            alignments: alignments
                .iter()
                .map(|a| Alignment::from_comrak(*a))
                .collect(),
            header,
            delimiter,
            rows,
        }
    }

    fn build_frontmatter(&self, lines: &Range<usize>, literal: &str) -> FrontMatter {
        let format = match self.line_content(lines.start).trim() {
            "+++" => "toml",
            "{" | "}" => "json",
            _ => "yaml",
        };
        let content_start = self
            .starts
            .get(lines.start + 1)
            .copied()
            .unwrap_or(self.text.len());
        let last_line = lines.end.saturating_sub(1);
        let content_end = if last_line > lines.start {
            self.starts
                .get(last_line)
                .copied()
                .unwrap_or(self.text.len())
        } else {
            content_start
        };
        let content_end = content_end.min(self.text.len()).max(content_start);
        let mut entries = Vec::new();
        let mut line = lines.start + 1;
        while line < last_line {
            let r = self.line_content_range_of(line);
            let raw = &self.text[r.clone()];
            if let Some(colon) = find_yaml_colon(raw) {
                let key_raw = &raw[..colon];
                let key = key_raw.trim();
                if !key.is_empty() && !key.starts_with('#') && !key.starts_with('-') {
                    let key_ws = key_raw.len() - key_raw.trim_start().len();
                    let key_start = r.start + key_ws;
                    let value_raw = &raw[colon + 1..];
                    let value_ws = value_raw.len() - value_raw.trim_start().len();
                    let value_trim = value_raw.trim();
                    let value_start = r.start + colon + 1 + value_ws;
                    let value_end = value_start + value_trim.len();
                    entries.push(FrontMatterEntry {
                        key: key.to_string(),
                        value: value_trim.to_string(),
                        key_range: key_start..key_start + key.len(),
                        value_range: value_start..value_end,
                    });
                }
            }
            line += 1;
        }
        let _ = literal;
        FrontMatter {
            format: format.to_string(),
            range: self.whole_lines(lines),
            content: content_start..content_end,
            entries,
        }
    }
}

fn footnote_marker_end(line: &str) -> usize {
    // `[^label]:` followed by optional spaces.
    let bytes = line.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && bytes[i] == b' ' {
        i += 1;
    }
    if i + 2 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'^' {
        i += 2;
        while i < bytes.len() && bytes[i] != b']' {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b']' {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b':' {
            i += 1;
        }
        while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
            i += 1;
        }
    }
    i.min(line.len())
}

fn find_yaml_colon(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut in_single = false;
    let mut in_double = false;
    for (i, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b':' if !in_single
                && !in_double
                && (i + 1 == bytes.len() || bytes[i + 1] == b' ' || bytes[i + 1] == b'\t') =>
            {
                return Some(i);
            }
            _ => {}
        }
    }
    None
}

/// Split a table row line into cells, honouring backslash escapes.
pub fn split_table_cells(text: &str, line: &Range<usize>) -> Vec<TableCell> {
    let raw = &text[line.clone()];
    let bytes = raw.as_bytes();
    let mut cells = Vec::new();
    // Skip leading whitespace and optional leading pipe.
    let mut i = 0usize;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i < bytes.len() && bytes[i] == b'|' {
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
                cells.push(make_cell(text, line.start, cell_start, j));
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
    let tail_end = bytes.len().min(raw.len());
    if !ended_with_pipe || cell_start < tail_end {
        let cell = make_cell(text, line.start, cell_start, tail_end);
        let is_blank_tail = ended_with_pipe
            && cell.content.start == cell.content.end
            && text[line.start + cell_start.min(raw.len())..line.start + tail_end]
                .trim()
                .is_empty();
        if !is_blank_tail {
            cells.push(cell);
        }
    }
    cells
}

fn make_cell(text: &str, line_start: usize, start: usize, end: usize) -> TableCell {
    let end = end.min(text.len().saturating_sub(line_start)) + line_start;
    let mut s = line_start + start.min(end.saturating_sub(line_start));
    let mut e = end;
    while s < e && matches!(text.as_bytes()[s], b' ' | b'\t') {
        s += 1;
    }
    while e > s && matches!(text.as_bytes()[e - 1], b' ' | b'\t') {
        e -= 1;
    }
    TableCell { content: s..e }
}

fn collect_outline(
    node: &Node,
    text: &str,
    starts: &[usize],
    outline: &mut Vec<Heading>,
    slug_counts: &mut std::collections::HashMap<String, usize>,
) {
    for child in node.children() {
        let data = child.data();
        if let NodeValue::Heading(h) = &data.value {
            let sp = data.sourcepos;
            let line = sp.start.line.saturating_sub(1);
            let start_byte =
                starts.get(line).copied().unwrap_or(0) + sp.start.column.saturating_sub(1);
            let end_line = sp.end.line.saturating_sub(1);
            let end_byte = starts.get(end_line).copied().unwrap_or(0) + sp.end.column;
            let range = start_byte..end_byte.min(text.len());
            // Content: strip ATX markers from the first line.
            let content = if h.setext {
                let first_start = starts.get(line).copied().unwrap_or(0);
                let content_end = if end_line > line {
                    line_content_range(text, starts, end_line - 1).end
                } else {
                    range.end
                };
                first_start..content_end.max(first_start)
            } else {
                let lr = line_content_range(text, starts, line);
                let raw = &text[lr.clone()];
                let mut i = 0;
                let b = raw.as_bytes();
                while i < b.len() && b[i] == b' ' && i < 3 {
                    i += 1;
                }
                while i < b.len() && b[i] == b'#' {
                    i += 1;
                }
                while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
                    i += 1;
                }
                let cs = lr.start + i.min(raw.len());
                let mut ce = lr.end;
                while ce > cs && matches!(text.as_bytes()[ce - 1], b' ' | b'\t') {
                    ce -= 1;
                }
                // Strip an optional closing sequence of hashes.
                if ce > cs && text.as_bytes()[ce - 1] == b'#' {
                    let mut j = ce;
                    while j > cs && text.as_bytes()[j - 1] == b'#' {
                        j -= 1;
                    }
                    let before = j;
                    let mut k = before;
                    while k > cs && matches!(text.as_bytes()[k - 1], b' ' | b'\t') {
                        k -= 1;
                    }
                    if k < before {
                        ce = k;
                        while ce > cs && matches!(text.as_bytes()[ce - 1], b' ' | b'\t') {
                            ce -= 1;
                        }
                    } else if before == cs {
                        ce = cs;
                    }
                }
                cs..ce.max(cs)
            };
            let inline_src = &text[content.clone()];
            let plain = crate::inline::plain_text(inline_src);
            let text_label = if plain.trim().is_empty() {
                "(untitled)".to_string()
            } else {
                plain.trim().to_string()
            };
            let base = slugify(&text_label);
            let count = slug_counts.entry(base.clone()).or_insert(0);
            let anchor = if *count == 0 {
                base.clone()
            } else {
                format!("{base}-{}", *count)
            };
            *count += 1;
            outline.push(Heading {
                level: h.level,
                text: text_label,
                range,
                content,
                line,
                anchor,
            });
        }
        collect_outline(&child, text, starts, outline, slug_counts);
    }
}

fn collect_link_refs(node: &Node, out: &mut Vec<LinkRef>) {
    for child in node.children() {
        if let NodeValue::LinkReferenceDefinition(def) = &child.data().value {
            out.push(LinkRef {
                label: def.label.clone(),
                url: def.url.clone(),
                title: def.title.clone(),
            });
        }
        collect_link_refs(&child, out);
    }
}

/// GitHub-style heading slug.
pub fn slugify(text: &str) -> String {
    let mut out = String::new();
    for ch in text.trim().chars() {
        if ch.is_alphanumeric() {
            for lower in ch.to_lowercase() {
                out.push(lower);
            }
        } else if ch == ' ' || ch == '-' || ch == '_' {
            out.push('-');
        }
    }
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    out.trim_matches('-').to_string()
}

impl ParsedDoc {
    /// Index of the top-level block containing `offset`, if any.
    pub fn top_level_index_at(&self, offset: usize) -> Option<usize> {
        // Blocks are sorted by range; binary search by start then verify.
        let idx = self
            .blocks
            .partition_point(|b| b.range.start <= offset)
            .checked_sub(1)?;
        let b = &self.blocks[idx];
        if offset <= b.range.end {
            Some(idx)
        } else {
            None
        }
    }

    pub fn block_at(&self, offset: usize) -> Option<&Block> {
        self.top_level_index_at(offset).map(|i| &self.blocks[i])
    }

    /// Iterate all blocks depth-first, including nested blocks.
    pub fn all_blocks(&self) -> Vec<&Block> {
        fn push<'a>(blocks: &'a [Block], out: &mut Vec<&'a Block>) {
            for b in blocks {
                out.push(b);
                match &b.kind {
                    BlockKind::BlockQuote { children }
                    | BlockKind::FootnoteDef { children, .. } => push(children, out),
                    BlockKind::List(list) => {
                        for item in &list.items {
                            push(&item.children, out);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        push(&self.blocks, &mut out);
        out
    }

    /// Nearest enclosing top-level block index for a heading/outline jump.
    pub fn top_level_index_for_line(&self, line: usize) -> Option<usize> {
        self.blocks
            .iter()
            .position(|b| line >= b.lines.start && line < b.lines.end)
    }
}

/// Compute line start offsets for a document that might have been edited
/// (used by views to map byte offsets to lines cheaply).
pub fn line_index(text: &str) -> Vec<usize> {
    line_starts(text)
}

pub fn line_number_for_offset(starts: &[usize], offset: usize) -> usize {
    line_of_offset(starts, offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src<'a>(text: &'a str, r: &Range<usize>) -> &'a str {
        &text[r.clone()]
    }

    #[test]
    fn parses_heading_paragraph_and_ranges() {
        let text = "# Title\n\nHello *world*.\nSecond line.\n";
        let doc = parse_markdown(text);
        assert_eq!(doc.blocks.len(), 2);
        let BlockKind::Heading {
            level,
            content,
            marker,
            ..
        } = &doc.blocks[0].kind
        else {
            panic!("expected heading");
        };
        assert_eq!(*level, 1);
        assert_eq!(src(text, content), "Title");
        assert_eq!(src(text, marker), "# ");
        assert_eq!(doc.blocks[0].range, 0..7);
        let BlockKind::Paragraph { content } = &doc.blocks[1].kind else {
            panic!("expected paragraph");
        };
        assert_eq!(src(text, content), "Hello *world*.\nSecond line.");
        assert_eq!(doc.outline.len(), 1);
        assert_eq!(doc.outline[0].text, "Title");
        assert_eq!(doc.outline[0].anchor, "title");
        assert_eq!(doc.outline[0].line, 0);
    }

    #[test]
    fn atx_heading_with_closing_hashes() {
        let text = "## Heading ##  \n";
        let doc = parse_markdown(text);
        let BlockKind::Heading {
            content, closing, ..
        } = &doc.blocks[0].kind
        else {
            panic!();
        };
        assert_eq!(src(text, content), "Heading");
        assert!(closing.is_some());
        assert_eq!(doc.outline[0].text, "Heading");
    }

    #[test]
    fn setext_heading() {
        let text = "Setext Title\n============\n\nBody\n";
        let doc = parse_markdown(text);
        let BlockKind::Heading {
            level,
            setext,
            content,
            ..
        } = &doc.blocks[0].kind
        else {
            panic!();
        };
        assert_eq!(*level, 1);
        assert!(*setext);
        assert_eq!(src(text, content), "Setext Title");
    }

    #[test]
    fn unicode_columns_map_to_bytes() {
        let text = "# Héllo 😀 wörld\n\nSome ünïcode **bold** text\n";
        let doc = parse_markdown(text);
        let BlockKind::Heading { content, .. } = &doc.blocks[0].kind else {
            panic!();
        };
        assert_eq!(src(text, content), "Héllo 😀 wörld");
        let BlockKind::Paragraph { content } = &doc.blocks[1].kind else {
            panic!();
        };
        assert_eq!(src(text, content), "Some ünïcode **bold** text");
        assert_eq!(doc.outline[0].text, "Héllo 😀 wörld");
    }

    #[test]
    fn fenced_code_block_ranges() {
        let text = "Intro\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\nOutro\n";
        let doc = parse_markdown(text);
        assert_eq!(doc.blocks.len(), 3);
        let BlockKind::CodeBlock(cb) = &doc.blocks[1].kind else {
            panic!();
        };
        assert!(cb.fenced);
        assert_eq!(cb.info, "rust");
        assert_eq!(
            src(text, &cb.content),
            "fn main() {\n    println!(\"hi\");\n}\n"
        );
        assert_eq!(src(text, cb.info_range.as_ref().unwrap()), "rust");
        assert_eq!(src(text, cb.fence.as_ref().unwrap()), "```rust");
        assert_eq!(
            src(text, &doc.blocks[1].range),
            "```rust\nfn main() {\n    println!(\"hi\");\n}\n```"
        );
    }

    #[test]
    fn unclosed_fence_extends_to_eof() {
        let text = "```py\nprint(1)\n";
        let doc = parse_markdown(text);
        let BlockKind::CodeBlock(cb) = &doc.blocks[0].kind else {
            panic!();
        };
        assert_eq!(src(text, &cb.content), "print(1)\n");
    }

    #[test]
    fn lists_tasks_and_items() {
        let text = "- [x] done\n  continued\n- [ ] todo\n\n1. first\n2. second\n";
        let doc = parse_markdown(text);
        let BlockKind::List(bullets) = &doc.blocks[0].kind else {
            panic!();
        };
        assert!(!bullets.ordered);
        assert_eq!(bullets.items.len(), 2);
        assert_eq!(bullets.items[0].task, Some(true));
        assert_eq!(
            src(text, bullets.items[0].checkbox.as_ref().unwrap()),
            "[x]"
        );
        assert_eq!(src(text, &bullets.items[0].marker), "- [x] ");
        assert_eq!(
            src(text, &bullets.items[0].range),
            "- [x] done\n  continued"
        );
        let BlockKind::Paragraph { content } = &bullets.items[0].children[0].kind else {
            panic!();
        };
        assert_eq!(src(text, content), "done\n  continued");
        assert_eq!(bullets.items[1].task, Some(false));
        let BlockKind::List(ordered) = &doc.blocks[1].kind else {
            panic!();
        };
        assert!(ordered.ordered);
        assert_eq!(ordered.start, 1);
        assert_eq!(ordered.items.len(), 2);
        assert_eq!(src(text, &ordered.items[1].marker), "2. ");
    }

    #[test]
    fn nested_lists() {
        let text = "- a\n  - b\n  - c\n- d\n";
        let doc = parse_markdown(text);
        let BlockKind::List(list) = &doc.blocks[0].kind else {
            panic!();
        };
        assert_eq!(list.items.len(), 2);
        let nested = list.items[0]
            .children
            .iter()
            .find_map(|b| match &b.kind {
                BlockKind::List(l) => Some(l),
                _ => None,
            })
            .expect("nested list");
        assert_eq!(nested.items.len(), 2);
    }

    #[test]
    fn table_cells_and_alignment() {
        let text = "| Name | Value |\n| :--- | ---: |\n| alpha | `1|2` |\n| beta | 3 |\n";
        let doc = parse_markdown(text);
        let BlockKind::Table(t) = &doc.blocks[0].kind else {
            panic!("expected table, got {:?}", doc.blocks);
        };
        assert_eq!(t.alignments, vec![Alignment::Left, Alignment::Right]);
        assert_eq!(t.header.cells.len(), 2);
        assert_eq!(src(text, &t.header.cells[0].content), "Name");
        assert_eq!(src(text, &t.header.cells[1].content), "Value");
        assert_eq!(t.rows.len(), 2);
        assert_eq!(src(text, &t.rows[0].cells[0].content), "alpha");
        assert_eq!(src(text, &t.rows[1].cells[1].content), "3");
        assert_eq!(src(text, &t.delimiter), "| :--- | ---: |");
    }

    #[test]
    fn table_without_outer_pipes_and_escaped_pipe() {
        let text = "a | b\n--- | ---\n1 \\| 2 | 3\n";
        let doc = parse_markdown(text);
        let BlockKind::Table(t) = &doc.blocks[0].kind else {
            panic!();
        };
        assert_eq!(t.header.cells.len(), 2);
        assert_eq!(src(text, &t.rows[0].cells[0].content), "1 \\| 2");
        assert_eq!(src(text, &t.rows[0].cells[1].content), "3");
    }

    #[test]
    fn frontmatter_is_detected_and_not_rendered_as_blocks() {
        let text = "---\ntitle: \"Hello: World\"\nauthor: Ada\ntags:\n  - one\n---\n\n# Body\n";
        let doc = parse_markdown(text);
        let fm = doc.frontmatter.as_ref().expect("frontmatter");
        assert_eq!(fm.format, "yaml");
        assert_eq!(fm.entries.len(), 3);
        assert_eq!(fm.entries[0].key, "title");
        assert_eq!(fm.entries[0].value, "\"Hello: World\"");
        assert_eq!(fm.entries[1].key, "author");
        assert_eq!(fm.entries[1].value, "Ada");
        assert!(matches!(doc.blocks[0].kind, BlockKind::FrontMatter(_)));
        assert!(matches!(doc.blocks[1].kind, BlockKind::Heading { .. }));
        assert_eq!(doc.outline.len(), 1);
    }

    #[test]
    fn footnote_definitions_and_blocks() {
        let text = "Text[^note].\n\n[^note]: The note\n    continues.\n";
        let doc = parse_markdown(text);
        assert_eq!(doc.footnote_defs.len(), 1);
        assert_eq!(doc.footnote_defs[0].label, "note");
        let BlockKind::FootnoteDef {
            label,
            marker,
            children,
        } = &doc.blocks[1].kind
        else {
            panic!("{:?}", doc.blocks);
        };
        assert_eq!(label, "note");
        assert_eq!(src(text, marker), "[^note]: ");
        assert_eq!(children.len(), 1);
    }

    #[test]
    fn blockquote_children() {
        let text = "> quote line one\n> quote line two\n";
        let doc = parse_markdown(text);
        let BlockKind::BlockQuote { children } = &doc.blocks[0].kind else {
            panic!();
        };
        assert_eq!(children.len(), 1);
        let BlockKind::Paragraph { content } = &children[0].kind else {
            panic!();
        };
        assert_eq!(src(text, content), "quote line one\n> quote line two");
    }

    #[test]
    fn math_blocks_and_inline_math() {
        let text = "$$\na^2 + b^2\n$$\n\nInline $x^2$ math.\n";
        let doc = parse_markdown(text);
        let BlockKind::MathBlock { content, .. } = &doc.blocks[0].kind else {
            panic!("{:?}", doc.blocks);
        };
        assert_eq!(src(text, content), "a^2 + b^2\n");
        assert!(matches!(doc.blocks[1].kind, BlockKind::Paragraph { .. }));
    }

    #[test]
    fn thematic_break_and_html() {
        let text = "---\n\n<div>hi</div>\n";
        let doc = parse_markdown(text);
        assert!(matches!(doc.blocks[0].kind, BlockKind::ThematicBreak));
        assert!(matches!(doc.blocks[1].kind, BlockKind::HtmlBlock { .. }));
    }

    #[test]
    fn outline_slugs_are_unique() {
        let text = "# Intro\n\n## Intro\n\n### Intro\n\n## Hello, World!\n";
        let doc = parse_markdown(text);
        let anchors: Vec<&str> = doc.outline.iter().map(|h| h.anchor.as_str()).collect();
        assert_eq!(anchors, vec!["intro", "intro-1", "intro-2", "hello-world"]);
    }

    #[test]
    fn crlf_document_ranges() {
        let text = "# Title\r\n\r\nParagraph line one\r\nline two\r\n";
        let doc = parse_markdown(text);
        assert_eq!(doc.blocks.len(), 2);
        let BlockKind::Heading { content, .. } = &doc.blocks[0].kind else {
            panic!();
        };
        assert_eq!(src(text, content), "Title");
        let BlockKind::Paragraph { content } = &doc.blocks[1].kind else {
            panic!();
        };
        assert_eq!(src(text, content), "Paragraph line one\r\nline two");
    }

    #[test]
    fn all_blocks_includes_nested() {
        let text = "- a\n  > quoted\n- b\n";
        let doc = parse_markdown(text);
        let all = doc.all_blocks();
        let kinds: Vec<&str> = all.iter().map(|b| b.type_name()).collect();
        assert_eq!(
            kinds,
            vec![
                "Bullet list",
                "Paragraph",
                "Quote",
                "Paragraph",
                "Paragraph"
            ]
        );
        let contents: Vec<&str> = all
            .iter()
            .filter_map(|b| b.editable_content())
            .map(|range| &text[range])
            .collect();
        assert_eq!(contents, vec!["a", "quoted", "b"]);
    }

    fn incremental_step(parsed: &ParsedDoc, old: &str, new: &str) -> ParsedDoc {
        let full = parse_markdown(new);
        let result = parse_markdown_incremental(parsed, old, new);
        assert_eq!(result, full, "incremental mismatch for {new:?}");
        result
    }

    fn run_replace_sequence(initial: &str, edits: &[(&str, &str)]) -> ParsedDoc {
        let mut text = initial.to_string();
        let mut parsed = parse_markdown(&text);
        for (from, to) in edits {
            let next = text.replacen(from, to, 1);
            assert_ne!(next, text, "replacement {from:?} did not apply");
            parsed = incremental_step(&parsed, &text, &next);
            text = next;
        }
        assert_eq!(parsed.source_len, text.len());
        parsed
    }

    fn run_append_sequence(initial: &str, chunks: &[&str]) -> ParsedDoc {
        let mut text = initial.to_string();
        let mut parsed = parse_markdown(&text);
        for chunk in chunks {
            let next = format!("{text}{chunk}");
            parsed = incremental_step(&parsed, &text, &next);
            text = next;
        }
        assert_eq!(parsed.source_len, text.len());
        parsed
    }

    #[test]
    fn incremental_edit_sequences_match_full_parse() {
        run_replace_sequence(
            "---\ntitle: Demo\nauthor: Ada\n---\n\n# Intro\n\nAlpha **bold** paragraph\ncontinued line.\n\n## Alpha\n\n- item one\n- item two\n\n> quoted text\n\n```rust\nfn main() {}\n```\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n[ref]: https://example.com\n\nText[^note].\n\n[^note]: Note body\n\nEnd.\n",
            &[
                (
                    "Alpha **bold** paragraph",
                    "Alpha **bold** edited paragraph",
                ),
                ("continued line.", "second line."),
                ("**bold**", "*bold*"),
                ("End.", "End!"),
                ("End!", "End! More"),
            ],
        );
        run_replace_sequence(
            "Alpha héllo 😀\ncontinued\n\n# Next\n\nTail\n",
            &[
                ("héllo 😀", "héllo 😀 there"),
                ("continued", "continuéd"),
                ("Tail", "Tail!"),
            ],
        );
        run_replace_sequence(
            "# Title\r\n\r\nParagraph line one with spaces   \r\nline two continues   \r\n\r\n## Next\r\n\r\nTail paragraph.\r\n",
            &[
                ("line one with", "line one edited with"),
                ("line two continues", "line two changed"),
                ("Tail paragraph.", "Tail paragraph!"),
            ],
        );
        run_append_sequence("# Title\n\nBody paragraph.\n\n", &["Hello", " world", "!"]);
        run_append_sequence(
            "# Title\r\n\r\nBody paragraph.\r\n\r\n",
            &["Tail", " again"],
        );
        run_append_sequence(
            "# Title\n\nBody paragraph\nsecond line.\n",
            &["x", "y", " z"],
        );
        run_append_sequence("# Title\r\n\r\nBody paragraph\r\nsecond line.\r\n", &["x"]);
    }

    fn assert_fast_path(previous: &ParsedDoc, old: &str, new: &str) -> ParsedDoc {
        let fast = incremental_fast_path(previous, old, new)
            .unwrap_or_else(|| panic!("expected incremental fast path for {new:?}"));
        let full = parse_markdown(new);
        assert_eq!(fast, full, "fast path mismatch for {new:?}");
        fast
    }

    fn assert_fallback(previous: &ParsedDoc, old: &str, new: &str) {
        assert!(
            incremental_fast_path(previous, old, new).is_none(),
            "expected full-parser fallback for {new:?}"
        );
        incremental_step(previous, old, new);
    }

    #[test]
    fn incremental_fenced_code_edits_use_fast_path() {
        let mut text = "---\ntitle: Demo\n---\n\n# Intro\n\nBefore paragraph.\n\n```rust\nfn main() {\n    println!(\"hi\");\n}\n```\n\n## After\n\nTail[^n].\n\n[^n]: note\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\n~~~\nplain\n~~~\n".to_string();
        let mut parsed = parse_markdown(&text);
        let edits = [
            ("fn main()", "fn main2()"),
            ("println!(\"hi\")", "println!(\"héllo 😀\")"),
            ("fn main2() {\n", "fn main2() {\n    let answer = 42;\n"),
            ("    let answer = 42;\n", ""),
            ("    println!(\"héllo 😀\");", "    print(\"héllo 😀\");"),
            ("plain", "plain\nsecond"),
            ("plain\nsecond", "plain x\nsecond"),
        ];
        for (from, to) in edits {
            let next = text.replacen(from, to, 1);
            assert_ne!(next, text, "replacement {from:?} did not apply");
            parsed = assert_fast_path(&parsed, &text, &next);
            text = next;
        }
        assert_eq!(parsed.source_len, text.len());
        assert_eq!(parsed.lines, line_starts(&text));
    }

    #[test]
    fn incremental_fenced_code_handles_crlf_and_varied_fences() {
        let crlf =
            "# Title\r\n\r\n```python\r\ndef greet():\r\n    return 'hi'\r\n```\r\n\r\nAfter\r\n";
        let mut parsed = parse_markdown(crlf);
        let next = crlf.replacen("return 'hi'", "return 'hello'\r\n# done", 1);
        assert_ne!(next, crlf);
        parsed = assert_fast_path(&parsed, crlf, &next);
        assert_eq!(parsed.lines, line_starts(&next));
        let after = crlf.replacen("return 'hi'", "return 'hello'", 1);
        assert_fast_path(&parse_markdown(crlf), crlf, &after);

        let long_fence = "Intro\n\n````markdown\n```rust\nlet a = 1;\n```\n````\n\nOutro\n";
        let edited = long_fence.replacen("let a = 1;", "let a = 2;", 1);
        assert_fast_path(&parse_markdown(long_fence), long_fence, &edited);

        let tilde = "A\n\n~~~js\nconst x = 1;\n~~~\n\nB\n";
        let edited = tilde.replacen("const x = 1;", "const x = 2;\nconst y = 3;", 1);
        assert_fast_path(&parse_markdown(tilde), tilde, &edited);

        let empty = "A\n\n```\n```\n\nB\n";
        let edited = empty.replacen("```\n```", "```\ncode\n```", 1);
        assert_fast_path(&parse_markdown(empty), empty, &edited);
    }

    #[test]
    fn incremental_fenced_code_differential_edits_match_full_parse() {
        let text = "---\ntitle: Diff\n---\n\n# Head\n\nBefore **bold**.\n\n```rust\nfn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\n```\n\n## After\n\nTail[^n].\n\n[^n]: note\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\nEnd with `inline` and [ref].\n\n[ref]: https://example.com\n";
        let parsed = parse_markdown(text);
        let block_idx = parsed
            .blocks
            .iter()
            .position(|b| matches!(&b.kind, BlockKind::CodeBlock(cb) if cb.fenced))
            .expect("fenced code block");
        let BlockKind::CodeBlock(cb) = &parsed.blocks[block_idx].kind else {
            panic!();
        };
        let content = text[cb.content.clone()].to_string();
        let insertions = [
            "", "x", " ", "\n", "\r\n", "é", "😀", "```", "~~~", "  ```", "\n```\n", "\n~~~\n",
            "fn", "{ }", "\n\n",
        ];
        for at in 0..=content.len() {
            if !content.is_char_boundary(at) {
                continue;
            }
            for insertion in insertions {
                let mut next = String::with_capacity(text.len() + insertion.len());
                next.push_str(&text[..cb.content.start + at]);
                next.push_str(insertion);
                next.push_str(&text[cb.content.start + at..]);
                incremental_step(&parsed, text, &next);
            }
            for len in [1usize, 2, 5, 20] {
                if at + len > content.len() || !content.is_char_boundary(at + len) {
                    continue;
                }
                let mut next = String::with_capacity(text.len());
                next.push_str(&text[..cb.content.start + at]);
                next.push_str(&text[cb.content.start + at + len..]);
                incremental_step(&parsed, text, &next);
            }
        }
    }

    #[test]
    fn incremental_fenced_code_unsafe_edits_fallback() {
        let cases = [
            (
                "```rust\nlet x = 1;\n```\n\nAfter\n",
                "```rust\n```\nlet x = 1;\n```\n\nAfter\n",
            ),
            ("```\ncode\n```\n", "```\ncode```\n"),
            ("```\ncode\n```\n", "```\ncode\n```\n\nTail\n"),
            ("```rust\ncode\n```\n", "```python\ncode\n```\n"),
            ("```rust\ncode\n```\n", "```rust\ncode\n````\n"),
            ("```rust\ncode\n```\n", "```rust\ncode\n  ```\n"),
            ("```rust\ncode\n```\n", "```rust\ncode\n    ```\n"),
            ("```rust\ncode\n```\n", "```rust\ncode\n  x```\n"),
            ("```\ncode\n```\n", "```\ncode\n``` \n"),
            ("```py\nprint(1)\n", "```py\nprint(2)\n"),
            ("    indented code\n", "    indented codex\n"),
            (
                "- item\n\n  ```\n  code\n  ```\n",
                "- item\n\n  ```\n  codex\n  ```\n",
            ),
            (
                "> quoted\n>\n> ```\n> code\n> ```\n",
                "> quoted\n>\n> ```\n> codex\n> ```\n",
            ),
            ("```\ncode\n```\n", "```\ncode\n```x\n"),
        ];
        for (old, new) in cases {
            let parsed = parse_markdown(old);
            assert_fallback(&parsed, old, new);
        }
    }

    #[test]
    fn incremental_unsafe_edits_match_full_parse() {
        let cases = [
            ("# Title\n\nBody\n", "# Titlex\n\nBody\n"),
            (
                "# Heading\n\n- item\n- two\n",
                "# Heading\n\n- item edited\n- two\n",
            ),
            (
                "A | B\n| --- | --- |\n1 | 2\n",
                "A | B\n| --- | --- |\n1 | x\n",
            ),
            ("> quote\n", "> quoted\n"),
            ("```rust\ncode\n```\n", "```rust\ncodex\n```\n"),
            (
                "---\ntitle: x\n---\n\nBody\n",
                "---\ntitle: y\n---\n\nBody\n",
            ),
            ("[ref]: https://a\n\nBody\n", "[ref]: https://b\n\nBody\n"),
            ("Body\n", "# Body\n"),
            ("Body\n", "- Body\n"),
            ("Body\n", "---\n"),
            ("Body\n", "[x]: https://example.com\n"),
            ("Body\n", "[^x]: note\n"),
            ("Alpha\nBeta\n\nTail\n", "Alpha\n---\n\nTail\n"),
            ("A | B\nC | D\n\nTail\n", "A | B\n--- | ---\n\nTail\n"),
            ("# Title\n\nBody\n", "# Title\n\nBody\nMore\n"),
            (
                "# Title\n\nLine one\nline two\n",
                "# Title\n\nLine one line two\n",
            ),
            (
                "First\n\nSecond\n\nThird\n",
                "First x\n\nSecond y\n\nThird\n",
            ),
            ("Body\n\n---\n", "---\n\n---\n"),
            ("```rust\ncode\n", "```rust\ncodex\n"),
            ("# Title\n", "# Title\nx"),
            (
                "* Loose one\n\ncafé  Second paragraph\n",
                "* Loose one\n\n  Second paragraph\n",
            ),
        ];
        for (old, new) in cases {
            let parsed = parse_markdown(old);
            incremental_step(&parsed, old, new);
        }
    }
}
