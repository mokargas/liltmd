use std::collections::HashMap;
use std::ops::Range;

use eframe::egui::{Pos2, Rect};
use liltmd_core::markdown::{Block, BlockKind, ParsedDoc};
use liltmd_core::{TextEdit, Transaction};

use crate::doc::{OpenDoc, ParseService};
use crate::sync::SyncState;
use crate::views::table_ui::TableUiState;

#[derive(Clone)]
pub struct InlineEdit {
    pub top_block: usize,
    pub block: Block,
    pub content: Range<usize>,
    pub buffer: String,
    pub original: String,
    pub base_rev: u64,
    pub focus_requested: bool,
    pub select_all: bool,
    pub pending_cursor: Option<usize>,
    /// Last known caret position in characters (updated every frame).
    pub last_caret: usize,
    pub restore_selection: Option<(usize, usize)>,
    pub selection_chars: Option<(usize, usize)>,
    pub selection_rect: Option<Rect>,
    pub editor_rect: Option<Rect>,
    pub caret_pos: Option<Pos2>,
    pub slash_request: Option<usize>,
    pub close: bool,
    pub synthetic_empty: bool,
}

#[derive(Clone)]
pub struct CodeEdit {
    pub top_block: usize,
    pub block: Block,
    pub content: Range<usize>,
    pub buffer: String,
    pub original: String,
    pub base_rev: u64,
    pub focus_requested: bool,
    pub is_math: bool,
    pub close: bool,
    pub editor_rect: Option<Rect>,
}

#[derive(Clone)]
pub struct SlashState {
    pub top_block: usize,
    /// Byte offset of the `/` in the edit buffer.
    pub slash_byte: usize,
    pub query: String,
    pub selected: usize,
    pub anchor: Pos2,
}

#[derive(Clone)]
pub struct DragState {
    pub from: usize,
    pub active: bool,
    pub started_at: Pos2,
}

#[derive(Clone)]
pub struct BlockMenuState {
    pub top_block: usize,
    pub pos: Pos2,
}

pub struct VisualViewState {
    pub active_edit: Option<InlineEdit>,
    pub code_edit: Option<CodeEdit>,
    pub table: TableUiState,
    pub slash: Option<SlashState>,
    pub drag: Option<DragState>,
    pub block_menu: Option<BlockMenuState>,
    pub hover_block: Option<usize>,
    pub pending_demo: Option<String>,
    pub code_cache: crate::rich::CodeCache,
    pub last_offset: f32,
    pub viewport: Option<Rect>,
    pub positions: Vec<(usize, f32, f32)>,
    pub height_cache: HashMap<usize, f32>,
    pub measured_rev: u64,
    /// Layout fingerprint of `height_cache` (see `rich::layout_key`).
    pub measured_key: u64,
    pub scroll_to_byte: Option<usize>,
    pub floating_rect: Option<Rect>,
    pub last_editor_rect: Option<Rect>,
    pub demo_done: bool,
}

impl Default for VisualViewState {
    fn default() -> Self {
        Self {
            active_edit: None,
            code_edit: None,
            table: TableUiState::default(),
            slash: None,
            drag: None,
            block_menu: None,
            hover_block: None,
            pending_demo: None,
            code_cache: HashMap::new(),
            last_offset: 0.0,
            viewport: None,
            positions: Vec::new(),
            height_cache: HashMap::new(),
            measured_rev: u64::MAX,
            measured_key: u64::MAX,
            scroll_to_byte: None,
            floating_rect: None,
            last_editor_rect: None,
            demo_done: false,
        }
    }
}

pub(super) fn char_to_byte(s: &str, char_index: usize) -> usize {
    if s.is_ascii() {
        return char_index.min(s.len());
    }
    s.char_indices()
        .nth(char_index)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

pub(super) fn byte_to_char(s: &str, byte: usize) -> usize {
    let byte = liltmd_core::text::floor_char_boundary(s, byte.min(s.len()));
    if s.is_ascii() {
        byte
    } else {
        s[..byte].chars().count()
    }
}

pub(super) fn apply_tx(doc: &mut OpenDoc, parse: &ParseService, tx: Transaction) -> bool {
    if tx.is_empty() {
        return false;
    }
    match doc.doc.apply(tx) {
        Ok(_) => {
            doc.refresh_parse(parse);
            true
        }
        Err(err) => {
            log::warn!("visual edit rejected: {err}");
            false
        }
    }
}

pub(super) fn tx_for_buffer_diff(
    original: &str,
    buffer: &str,
    offset: usize,
    label: &str,
) -> Option<Transaction> {
    let diff = Transaction::minimal_diff(original, buffer)?;
    let inserted_chars = diff.text.chars().count();
    let replaced_chars = original
        .get(diff.start..diff.end)
        .map(|s| s.chars().count())
        .unwrap_or(0);
    let (label, key) = if diff.start == diff.end && inserted_chars == 1 && !diff.text.contains('\n')
    {
        (label, Some("typing"))
    } else if diff.text.is_empty() && replaced_chars == 1 {
        ("Delete", Some("backspace"))
    } else {
        (label, None)
    };
    let mapped = TextEdit {
        start: offset + diff.start,
        end: offset + diff.end,
        text: diff.text,
    };
    let mut tx = Transaction::new(label).edit(mapped);
    if let Some(k) = key {
        tx = tx.merge_key(k);
    }
    Some(tx)
}

pub(super) fn find_leaf_in_block_by_start(block: &Block, content_start: usize) -> Option<&Block> {
    if let Some(c) = leaf_editable_content(block) {
        if c.start == content_start {
            return Some(block);
        }
    }
    match &block.kind {
        BlockKind::List(list) => {
            for item in &list.items {
                for child in &item.children {
                    if let Some(leaf) = find_leaf_in_block_by_start(child, content_start) {
                        return Some(leaf);
                    }
                }
            }
        }
        BlockKind::BlockQuote { children } | BlockKind::FootnoteDef { children, .. } => {
            for child in children {
                if let Some(leaf) = find_leaf_in_block_by_start(child, content_start) {
                    return Some(leaf);
                }
            }
        }
        _ => {}
    }
    None
}

pub(super) fn editable_leaf_containing(block: &Block, offset: usize) -> Option<&Block> {
    if let Some(c) = leaf_editable_content(block) {
        let start = block.range.start.min(c.start);
        if start <= offset && offset <= c.end {
            return Some(block);
        }
    }
    match &block.kind {
        BlockKind::List(list) => {
            for item in &list.items {
                for child in &item.children {
                    if let Some(leaf) = editable_leaf_containing(child, offset) {
                        return Some(leaf);
                    }
                }
            }
        }
        BlockKind::BlockQuote { children } | BlockKind::FootnoteDef { children, .. } => {
            for child in children {
                if let Some(leaf) = editable_leaf_containing(child, offset) {
                    return Some(leaf);
                }
            }
        }
        _ => {}
    }
    None
}

pub(super) fn find_editable_leaf(parsed: &ParsedDoc, offset: usize) -> Option<(usize, &Block)> {
    for (i, block) in parsed.blocks.iter().enumerate() {
        if let Some(leaf) = editable_leaf_containing(block, offset) {
            return Some((i, leaf));
        }
    }
    None
}

pub(super) fn list_item_at_content_start(parsed: &ParsedDoc, offset: usize) -> Option<usize> {
    parsed.blocks.iter().position(|b| {
        if let BlockKind::List(list) = &b.kind {
            list.items.iter().any(|item| {
                item.content_start == offset
                    || item.children.iter().any(|child| {
                        leaf_editable_content(child)
                            .map(|c| c.start == offset)
                            .unwrap_or(false)
                    })
            })
        } else {
            false
        }
    })
}

pub(super) fn find_rebound_leaf<'a>(
    block: &'a Block,
    old_start: usize,
    old_len: usize,
    text_now: &str,
    buffer: &str,
) -> Option<&'a Block> {
    if let Some(c) = leaf_editable_content(block) {
        if c.start >= old_start {
            let prefix = c.start - old_start;
            if prefix <= old_len
                && prefix <= buffer.len()
                && buffer.is_char_boundary(prefix)
                && text_now.get(c.clone()) == Some(&buffer[prefix..])
            {
                return Some(block);
            }
        }
    }
    match &block.kind {
        BlockKind::List(list) => {
            for item in &list.items {
                for child in &item.children {
                    if let Some(leaf) =
                        find_rebound_leaf(child, old_start, old_len, text_now, buffer)
                    {
                        return Some(leaf);
                    }
                }
            }
        }
        BlockKind::BlockQuote { children } | BlockKind::FootnoteDef { children, .. } => {
            for child in children {
                if let Some(leaf) = find_rebound_leaf(child, old_start, old_len, text_now, buffer) {
                    return Some(leaf);
                }
            }
        }
        _ => {}
    }
    None
}

/// Retarget an inline edit when typed Markdown prefix characters turn the
/// block into a list/heading/quote (including a bare list marker). The text
/// before the new content start is the syntax marker that is now owned by the
/// parsed block, so the edit buffer becomes the content suffix and the caret
/// shifts by the same byte offset.
pub(super) fn try_rebind_inline_edit(
    edit: &mut InlineEdit,
    parsed: &ParsedDoc,
    text_now: &str,
    old_start: usize,
) -> bool {
    if edit.buffer.is_empty() {
        return false;
    }
    let old_len = edit.buffer.len();
    let old_total_chars = edit.buffer.chars().count();
    let old_caret_byte =
        char_to_byte(&edit.buffer, edit.last_caret.min(old_total_chars)).min(old_len);
    for (idx, block) in parsed.blocks.iter().enumerate() {
        if let Some(leaf) = find_rebound_leaf(block, old_start, old_len, text_now, &edit.buffer) {
            let Some(content) = leaf_editable_content(leaf) else {
                continue;
            };
            let Some(new_slice) = text_now.get(content.clone()) else {
                continue;
            };
            let prefix = content.start.saturating_sub(old_start);
            let rel = old_caret_byte.saturating_sub(prefix).min(new_slice.len());
            let caret = byte_to_char(new_slice, rel);
            edit.top_block = idx;
            edit.block = leaf.clone();
            edit.content = content;
            edit.original = new_slice.to_string();
            edit.buffer = new_slice.to_string();
            edit.synthetic_empty = false;
            edit.pending_cursor = Some(caret);
            edit.restore_selection = None;
            edit.select_all = false;
            edit.selection_chars = None;
            edit.selection_rect = None;
            edit.editor_rect = None;
            edit.caret_pos = None;
            edit.slash_request = None;
            edit.focus_requested = true;
            edit.last_caret = caret;
            return true;
        }
    }
    for (idx, block) in parsed.blocks.iter().enumerate() {
        let BlockKind::List(list) = &block.kind else {
            continue;
        };
        for item in &list.items {
            if item.content_start < old_start || item.content_start > old_start + old_len {
                continue;
            }
            let prefix = item.content_start - old_start;
            if prefix <= edit.buffer.len()
                && edit.buffer.is_char_boundary(prefix)
                && edit.buffer[prefix..].trim().is_empty()
                && item.children.is_empty()
            {
                let offset = item.content_start;
                edit.top_block = idx;
                edit.block = Block {
                    range: offset..offset,
                    lines: 0..0,
                    kind: BlockKind::Paragraph {
                        content: offset..offset,
                    },
                };
                edit.content = offset..offset;
                edit.buffer = String::new();
                edit.original = String::new();
                edit.synthetic_empty = true;
                edit.pending_cursor = Some(0);
                edit.restore_selection = None;
                edit.select_all = false;
                edit.selection_chars = None;
                edit.selection_rect = None;
                edit.editor_rect = None;
                edit.caret_pos = None;
                edit.slash_request = None;
                edit.focus_requested = true;
                edit.last_caret = 0;
                return true;
            }
        }
    }
    false
}

pub(super) fn synthetic_inline_edit(doc: &OpenDoc, offset: usize) -> InlineEdit {
    let top_block = list_item_at_content_start(&doc.parsed, offset).unwrap_or(0);
    let block = Block {
        range: offset..offset,
        lines: 0..0,
        kind: BlockKind::Paragraph {
            content: offset..offset,
        },
    };
    InlineEdit {
        top_block,
        block,
        content: offset..offset,
        buffer: String::new(),
        original: String::new(),
        base_rev: doc.doc.revision(),
        focus_requested: true,
        select_all: false,
        pending_cursor: Some(0),
        restore_selection: None,
        selection_chars: None,
        selection_rect: None,
        editor_rect: None,
        caret_pos: None,
        slash_request: None,
        close: false,
        synthetic_empty: true,
        last_caret: 0,
    }
}

pub(super) fn inline_edit_at_offset(
    doc: &OpenDoc,
    offset: usize,
    allow_synthetic: bool,
) -> Option<InlineEdit> {
    if let Some((top, leaf)) = find_editable_leaf(&doc.parsed, offset) {
        if let Some(content) = leaf_editable_content(leaf) {
            let text = doc.doc.text();
            let slice = text.get(content.clone()).unwrap_or("");
            let rel = offset
                .clamp(content.start, content.end)
                .saturating_sub(content.start)
                .min(slice.len());
            let mut slot = None;
            start_inline_edit(
                &mut slot,
                top,
                leaf,
                content.clone(),
                &text,
                doc.doc.revision(),
                Some(byte_to_char(slice, rel)),
                false,
            );
            return slot;
        }
    }
    if allow_synthetic {
        Some(synthetic_inline_edit(doc, offset))
    } else {
        None
    }
}

/// Add a render-only empty paragraph leaf for a synthetic edit so the inline
/// editor can be painted inside an empty list item or between blocks. The
/// document and parsed model stay untouched; the real edit is insert-at-offset.
pub(super) fn inject_synthetic_leaf(parsed: &mut ParsedDoc, edit: &mut InlineEdit) {
    if parsed.blocks.is_empty() {
        return;
    }
    let offset = edit.content.start;
    if let Some(block) = parsed.blocks.get_mut(edit.top_block) {
        if let BlockKind::List(list) = &mut block.kind {
            for item in &mut list.items {
                if item.content_start == offset && item.children.is_empty() {
                    let leaf = Block {
                        range: offset..offset,
                        lines: item.lines.clone(),
                        kind: BlockKind::Paragraph {
                            content: offset..offset,
                        },
                    };
                    item.children.push(leaf.clone());
                    edit.block = leaf;
                    return;
                }
            }
        }
    }
    let leaf = Block {
        range: offset..offset,
        lines: 0..0,
        kind: BlockKind::Paragraph {
            content: offset..offset,
        },
    };
    let idx = parsed
        .blocks
        .iter()
        .position(|b| b.range.start > offset)
        .unwrap_or(parsed.blocks.len());
    parsed.blocks.insert(idx, leaf.clone());
    edit.top_block = idx;
    edit.block = leaf;
}

pub(super) fn mapped_click_byte(map: &[usize], rendered_idx: usize, content_len: usize) -> usize {
    if rendered_idx >= map.len() {
        content_len
    } else {
        map.get(rendered_idx)
            .copied()
            .unwrap_or(content_len)
            .min(content_len)
    }
}

pub(super) fn hard_break_for_text(text: &str) -> &'static str {
    if text.contains("\r\n") {
        "  \r\n"
    } else {
        "  \n"
    }
}

/// Find the top-level block whose editable content starts at `content_start`.
/// Covers inline-editable leaves (paragraphs, headings), code blocks and math
/// blocks, so a click on any of them opens the right editor.
pub(super) fn find_leaf(parsed: &ParsedDoc, content_start: usize) -> Option<(usize, &Block)> {
    parsed.blocks.iter().enumerate().find_map(|(i, b)| {
        let start = match &b.kind {
            BlockKind::Paragraph { content } => content.start,
            BlockKind::Heading { content, .. } => content.start,
            BlockKind::CodeBlock(cb) => cb.content.start,
            BlockKind::MathBlock { content, .. } => content.start,
            _ => return None,
        };
        if start == content_start {
            Some((i, b))
        } else {
            None
        }
    })
}

/// Which editor a clicked leaf opens.
pub(super) enum LeafAction {
    Inline,
    Code { is_math: bool },
    None,
}

pub(super) fn leaf_action(block: &Block) -> LeafAction {
    match &block.kind {
        BlockKind::Paragraph { .. } | BlockKind::Heading { .. } => LeafAction::Inline,
        BlockKind::CodeBlock(cb) if !cb.info.eq_ignore_ascii_case("mermaid") => {
            LeafAction::Code { is_math: false }
        }
        BlockKind::MathBlock { .. } => LeafAction::Code { is_math: true },
        _ => LeafAction::None,
    }
}

/// Open a code or math editor on an existing top-level block.
pub(super) fn start_code_edit(
    slot: &mut Option<CodeEdit>,
    top_block: usize,
    block: &Block,
    text: &str,
    revision: u64,
) {
    let (content, is_math) = match &block.kind {
        BlockKind::CodeBlock(cb) => (cb.content.clone(), false),
        BlockKind::MathBlock { content, .. } => (content.clone(), true),
        _ => return,
    };
    let buffer = text.get(content.clone()).unwrap_or("").to_string();
    *slot = Some(CodeEdit {
        top_block,
        block: block.clone(),
        content,
        original: buffer.clone(),
        buffer,
        base_rev: revision,
        focus_requested: true,
        is_math,
        close: false,
        editor_rect: None,
    });
}

pub(super) fn doc_insert_snippet(
    doc: &mut OpenDoc,
    sync: &mut SyncState,
    parse: &ParseService,
    snippet: &str,
) -> usize {
    let mut text = String::new();
    doc.doc.write_to(&mut text);
    let prefix = if text.is_empty() {
        ""
    } else if text.ends_with("\n\n") {
        ""
    } else if text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let at = text.len();
    let block_start = at + prefix.len();
    let mut insert = format!("{prefix}{snippet}");
    if !insert.ends_with('\n') {
        insert.push('\n');
    }
    if apply_tx(doc, parse, Transaction::insert("Insert block", at, insert)) {
        doc.source.cursor = block_start.min(doc.doc.len_bytes());
        doc.source.selection = None;
        sync.navigate_to(block_start);
    }
    block_start
}

pub(super) fn leaf_editable_content(block: &Block) -> Option<Range<usize>> {
    match &block.kind {
        BlockKind::Paragraph { content } => Some(content.clone()),
        BlockKind::Heading { content, .. } => Some(content.clone()),
        _ => None,
    }
}

pub(super) fn start_inline_edit(
    slot: &mut Option<InlineEdit>,
    top_block: usize,
    block: &Block,
    content: Range<usize>,
    text: &str,
    revision: u64,
    cursor_char: Option<usize>,
    select_all: bool,
) {
    let buffer = text.get(content.clone()).unwrap_or("").to_string();
    let total = buffer.chars().count();
    *slot = Some(InlineEdit {
        top_block,
        block: block.clone(),
        content,
        original: buffer.clone(),
        buffer,
        base_rev: revision,
        focus_requested: true,
        select_all,
        pending_cursor: Some(cursor_char.unwrap_or(total)),
        restore_selection: None,
        selection_chars: None,
        selection_rect: None,
        editor_rect: None,
        caret_pos: None,
        slash_request: None,
        close: false,
        synthetic_empty: false,
        last_caret: 0,
    });
}

pub(super) fn empty_inline_edit(revision: u64) -> InlineEdit {
    let block = Block {
        range: 0..0,
        lines: 0..0,
        kind: BlockKind::Paragraph { content: 0..0 },
    };
    InlineEdit {
        top_block: 0,
        block,
        content: 0..0,
        buffer: String::new(),
        original: String::new(),
        base_rev: revision,
        focus_requested: true,
        select_all: false,
        pending_cursor: Some(0),
        restore_selection: None,
        selection_chars: None,
        selection_rect: None,
        editor_rect: None,
        caret_pos: None,
        slash_request: None,
        close: false,
        synthetic_empty: true,
        last_caret: 0,
    }
}

/// Open an inline edit on the empty document so typing works immediately
/// (used when a new document is created).
pub fn begin_empty_edit(view: &mut VisualViewState, revision: u64) {
    view.active_edit = Some(empty_inline_edit(revision));
}

pub(super) fn start_empty_edit(view: &mut VisualViewState, doc: &OpenDoc) {
    view.active_edit = Some(empty_inline_edit(doc.doc.revision()));
}

pub(super) fn start_demo_slash(view: &mut VisualViewState, doc: &OpenDoc) {
    let parsed = &doc.parsed;
    if let Some((i, block)) = parsed
        .blocks
        .iter()
        .enumerate()
        .find(|(_, b)| matches!(b.kind, BlockKind::Paragraph { .. }))
    {
        if let BlockKind::Paragraph { content } = &block.kind {
            let text = doc.doc.text();
            let _ = &text;
            let buffer = "/".to_string();
            view.active_edit = Some(InlineEdit {
                top_block: i,
                block: block.clone(),
                content: content.clone(),
                original: buffer.clone(),
                buffer,
                base_rev: doc.doc.revision(),
                focus_requested: true,
                select_all: false,
                pending_cursor: None,
                restore_selection: None,
                selection_chars: None,
                selection_rect: None,
                editor_rect: None,
                caret_pos: Some(Pos2::new(0.0, 0.0)),
                slash_request: Some(0),
                close: false,
                synthetic_empty: false,
                last_caret: 0,
            });
            view.slash = Some(SlashState {
                top_block: i,
                slash_byte: 0,
                query: String::new(),
                selected: 0,
                anchor: Pos2::new(0.0, 0.0),
            });
        }
    }
}

/// Open the inline editor on a top-level paragraph/heading block after a
/// structural change, with an optional caret character position.
pub(super) fn reopen_edit_at_block(doc: &mut OpenDoc, top_block: usize, caret_char: Option<usize>) {
    let parsed = doc.parsed.clone();
    let Some(block) = parsed.blocks.get(top_block) else {
        return;
    };
    let Some(content) = leaf_editable_content(block) else {
        return;
    };
    let text = doc.doc.text();
    let mut slot = None;
    start_inline_edit(
        &mut slot,
        top_block,
        block,
        content,
        &text,
        doc.doc.revision(),
        caret_char,
        false,
    );
    doc.visual.view.active_edit = slot;
    doc.visual.view.slash = None;
}

/// Open the code or math editor on a freshly inserted block so the user can
/// type immediately (the "/code" + Enter flow). Stored on the document's view
/// state and carried into the frame slot by the slash handler.
pub(super) fn open_code_or_math_editor(doc: &mut OpenDoc, block_index: usize) {
    let parsed = doc.parsed.clone();
    let Some(b) = parsed.blocks.get(block_index).cloned() else {
        return;
    };
    let (content, is_math) = match &b.kind {
        BlockKind::CodeBlock(cb) if !cb.info.eq_ignore_ascii_case("mermaid") => {
            (cb.content.clone(), false)
        }
        BlockKind::MathBlock { content, .. } => (content.clone(), true),
        _ => return,
    };
    let text = doc.doc.text();
    let buffer = text.get(content.clone()).unwrap_or("").to_string();
    doc.visual.view.code_edit = Some(CodeEdit {
        top_block: block_index,
        block: b,
        content,
        original: buffer.clone(),
        buffer,
        base_rev: doc.doc.revision(),
        focus_requested: true,
        is_math,
        close: false,
        editor_rect: None,
    });
}
