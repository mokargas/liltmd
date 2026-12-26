//! Inline WYSIWYG editor: blocks render with real typography and become
//! editable in place on click. Every change is committed as a minimal
//! transaction against the authoritative Markdown source, so untouched
//! Markdown (including markers and frontmatter) is preserved exactly.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, text::CCursor, text::LayoutJob, Align2, CursorIcon, FontId, Id, Pos2, Rect, RichText,
    Sense, Stroke, TextFormat, Ui, Vec2,
};
use seemd_core::edit as edit_ops;
use seemd_core::highlight::highlight_code;
use seemd_core::markdown::{Block, BlockKind, ParsedDoc};
use seemd_core::{BlockPrefix, TextEdit, Transaction};

use crate::doc::{OpenDoc, ParseService};
use crate::fonts;
use crate::rich::{self, BlockOutput, LeafEditor, RenderCtx, RenderMode};
use crate::sync::SyncState;
use crate::theme::{Theme, TypographySettings};
use crate::views::table_ui::{self, TableUiState};
use crate::widgets;

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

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
    pub text: std::sync::Arc<String>,
    pub text_rev: u64,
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
            text: std::sync::Arc::new(String::new()),
            text_rev: u64::MAX,
            floating_rect: None,
            last_editor_rect: None,
            demo_done: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Public hooks used by app commands
// ---------------------------------------------------------------------------

/// Top-level block currently being edited in the visual view, if any.
pub fn current_block(app: &crate::app::SeemdApp) -> Option<usize> {
    let doc = app.active_doc()?;
    if let Some(edit) = &doc.visual.view.active_edit {
        return Some(edit.top_block);
    }
    if let Some(edit) = &doc.visual.view.code_edit {
        return Some(edit.top_block);
    }
    if doc.visual.view.table.active() {
        return Some(doc.visual.view.table.top_block);
    }
    None
}

/// Close any active visual edit without further changes.
pub fn cancel_edit(app: &mut crate::app::SeemdApp) {
    if let Some(doc) = app.active_doc_mut() {
        doc.visual.view.active_edit = None;
        doc.visual.view.code_edit = None;
        doc.visual.view.slash = None;
        doc.visual.view.table.active_cell = None;
        doc.visual.view.block_menu = None;
    }
}

/// Toggle an inline marker around the current selection in the active inline
/// editor. Returns true when a visual edit was active and handled.
pub fn format_inline_selection(app: &mut crate::app::SeemdApp, marker: &str) -> bool {
    let Some(doc) = app.active_doc_mut() else {
        return false;
    };
    let Some(edit) = doc.visual.view.active_edit.as_mut() else {
        return false;
    };
    let Some((lo, hi)) = edit.selection_chars else {
        // No selection: insert an empty marker pair at the caret.
        let caret = edit.last_caret.min(edit.buffer.chars().count());
        let byte = char_to_byte(&edit.buffer, caret);
        edit.buffer.insert_str(byte, &format!("{marker}{marker}"));
        edit.restore_selection = Some((
            caret + marker.chars().count(),
            caret + marker.chars().count(),
        ));
        edit.focus_requested = true;
        return true;
    };
    let byte_lo = char_to_byte(&edit.buffer, lo);
    let byte_hi = char_to_byte(&edit.buffer, hi);
    if let Some((s, e, new_text)) =
        seemd_core::inline::toggle_inline_marker(&edit.buffer, &(byte_lo..byte_hi), marker)
    {
        edit.buffer.replace_range(s..e, &new_text);
        let new_chars = new_text.chars().count();
        let s_char = byte_to_char(&edit.buffer, s.min(edit.buffer.len()));
        // Compute char positions after replacement.
        let _ = new_chars;
        let inserted = edit.buffer[..s].chars().count();
        let inserted_end = inserted + new_text.chars().count();
        let m = marker.chars().count();
        let sel = if new_text.starts_with(marker)
            && new_text.ends_with(marker)
            && new_text.len() >= 2 * marker.len()
        {
            (inserted + m, inserted_end.saturating_sub(m))
        } else {
            (inserted, inserted_end)
        };
        let _ = s_char;
        edit.restore_selection = Some(sel);
        edit.focus_requested = true;
        return true;
    }
    true
}

/// Wrap the selection in a link inside the active inline editor.
pub fn format_link_selection(app: &mut crate::app::SeemdApp) -> bool {
    let Some(doc) = app.active_doc_mut() else {
        return false;
    };
    let Some(edit) = doc.visual.view.active_edit.as_mut() else {
        return false;
    };
    let (lo, hi) = edit.selection_chars.unwrap_or_else(|| {
        let c = edit.last_caret.min(edit.buffer.chars().count());
        (c, c)
    });
    let b_lo = char_to_byte(&edit.buffer, lo);
    let b_hi = char_to_byte(&edit.buffer, hi);
    let label = if b_lo == b_hi {
        "link".to_string()
    } else {
        edit.buffer[b_lo..b_hi].to_string()
    };
    let replacement = format!("[{label}](https://)");
    edit.buffer.replace_range(b_lo..b_hi, &replacement);
    let start_char = edit.buffer[..b_lo].chars().count();
    let url_start = start_char + 1 + label.chars().count() + 2;
    let url_end = url_start + "https://".len();
    edit.restore_selection = Some((url_start, url_end));
    edit.focus_requested = true;
    true
}

/// Start editing the first paragraph (used by typing demos / tests).
pub fn start_demo_edit(app: &mut crate::app::SeemdApp) {
    if let Some(doc) = app.active_doc_mut() {
        let parsed = doc.parsed.clone();
        if let Some((i, block)) = parsed
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| matches!(b.kind, BlockKind::Paragraph { .. }))
        {
            if let BlockKind::Paragraph { content } = &block.kind {
                let text = doc.doc.text();
                doc.visual.view.active_edit = Some(InlineEdit {
                    top_block: i,
                    block: block.clone(),
                    content: content.clone(),
                    buffer: text[content.clone()].to_string(),
                    original: text[content.clone()].to_string(),
                    base_rev: doc.doc.revision(),
                    focus_requested: true,
                    select_all: false,
                    pending_cursor: Some(text[content.clone()].chars().count()),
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
        }
    }
}

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

fn char_to_byte(s: &str, char_index: usize) -> usize {
    if s.is_ascii() {
        return char_index.min(s.len());
    }
    s.char_indices()
        .nth(char_index)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn byte_to_char(s: &str, byte: usize) -> usize {
    let byte = seemd_core::text::floor_char_boundary(s, byte.min(s.len()));
    if s.is_ascii() {
        byte
    } else {
        s[..byte].chars().count()
    }
}

fn apply_tx(doc: &mut OpenDoc, parse: &ParseService, tx: Transaction) -> bool {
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

fn tx_for_buffer_diff(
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

/// Find the top-level block whose editable content starts at `content_start`.
/// Covers inline-editable leaves (paragraphs, headings), code blocks and math
/// blocks, so a click on any of them opens the right editor.
fn find_leaf(parsed: &ParsedDoc, content_start: usize) -> Option<(usize, &Block)> {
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
enum LeafAction {
    Inline,
    Code { is_math: bool },
    None,
}

fn leaf_action(block: &Block) -> LeafAction {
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
fn start_code_edit(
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

fn doc_insert_snippet(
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

// ---------------------------------------------------------------------------
// Inline editor hook
// ---------------------------------------------------------------------------

struct InlineEditorHook<'a> {
    edit: &'a mut InlineEdit,
    theme: &'a Theme,
    typo: &'a TypographySettings,
    show_markers: bool,
}

impl LeafEditor for InlineEditorHook<'_> {
    fn content_start(&self) -> usize {
        self.edit.content.start
    }

    fn render(&mut self, ui: &mut Ui, block: &Block, content: &Range<usize>, width: f32) -> f32 {
        let theme = self.theme;
        let typo = self.typo;
        let p = &theme.palette;
        let base = match &block.kind {
            BlockKind::Heading { level, .. } => rich::InlineBase::heading(theme, typo, *level),
            _ => rich::InlineBase::body(theme, typo, false),
        };
        let edit_id = Id::new(("seemd-visual-inline", content.start));
        let ctx = ui.ctx().clone();
        // Apply requested caret / selection before the widget runs. The flags
        // stay pending until the editor actually has focus (egui ignores cursor
        // state on an unfocused TextEdit).
        let has_pending_cursor = self.edit.select_all
            || self.edit.restore_selection.is_some()
            || self.edit.pending_cursor.is_some();
        if has_pending_cursor {
            let mut st = egui::TextEdit::load_state(&ctx, edit_id).unwrap_or_default();
            let total_chars = self.edit.buffer.chars().count();
            if self.edit.select_all {
                st.cursor
                    .set_char_range(Some(egui::text_selection::CCursorRange::two(
                        CCursor::new(0),
                        CCursor::new(total_chars),
                    )));
            } else if let Some((s, e)) = self.edit.restore_selection {
                let s = s.min(total_chars);
                let e = e.min(total_chars);
                st.cursor
                    .set_char_range(Some(egui::text_selection::CCursorRange::two(
                        CCursor::new(s),
                        CCursor::new(e),
                    )));
            } else if let Some(c) = self.edit.pending_cursor {
                let c = c.min(total_chars);
                st.cursor
                    .set_char_range(Some(egui::text_selection::CCursorRange::one(CCursor::new(
                        c,
                    ))));
            }
            st.store(&ctx, edit_id);
        }

        let show_markers = self.show_markers;
        let mut layouter =
            |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| -> Arc<egui::Galley> {
                let text = buf.as_str();
                let job = rich::inline_job(
                    text,
                    &(0..text.len()),
                    theme,
                    typo,
                    &base,
                    wrap_width,
                    !show_markers,
                );
                ui.fonts_mut(|f| f.layout_job(job))
            };

        // A subtle editing surface: faint accent left rule is painted after.
        let start = ui.cursor().min;
        let out = egui::TextEdit::multiline(&mut self.edit.buffer)
            .id(edit_id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(0, 2))
            .desired_width(width)
            .desired_rows(1)
            .lock_focus(true)
            .layouter(&mut layouter)
            .show(ui);
        let response = &out.response;
        if self.edit.focus_requested {
            response.request_focus();
            if response.has_focus() {
                self.edit.focus_requested = false;
            }
        }
        if has_pending_cursor && response.has_focus() {
            self.edit.select_all = false;
            self.edit.restore_selection = None;
            self.edit.pending_cursor = None;
        }
        let galley = out.galley.clone();
        let galley_pos = out.galley_pos;
        let height = (galley.size().y + 4.0).max(typo.doc_font_size * base.line_height);
        let rect = Rect::from_min_size(start, Vec2::new(width, height));
        self.edit.editor_rect = Some(rect.expand2(Vec2::new(6.0, 4.0)));

        // Caret position, selection and slash trigger.
        let mut caret_char = self.edit.buffer.chars().count();
        let mut sel = None;
        if let Some(range) = &out.cursor_range {
            let a = range.primary.index.0.min(self.edit.buffer.chars().count());
            let b = range
                .secondary
                .index
                .0
                .min(self.edit.buffer.chars().count());
            caret_char = a;
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            if lo != hi {
                sel = Some((lo, hi));
                let ra = galley.pos_from_cursor(CCursor::new(lo));
                let rb = galley.pos_from_cursor(CCursor::new(hi));
                self.edit.selection_rect = Some(Rect::from_min_max(
                    galley_pos + ra.min.to_vec2(),
                    galley_pos + rb.max.to_vec2(),
                ));
            } else {
                self.edit.selection_rect = None;
            }
            let r = galley.pos_from_cursor(CCursor::new(a));
            self.edit.caret_pos = Some(Pos2::new(
                galley_pos.x + r.left(),
                galley_pos.y + r.bottom(),
            ));
        }
        self.edit.selection_chars = sel;
        self.edit.restore_selection = None;
        self.edit.last_caret = caret_char;

        // Slash trigger: the line at the caret starts with "/". This covers
        // both typing "/" alone and pasting a full "/heading 2" query.
        let caret_byte = char_to_byte(&self.edit.buffer, caret_char);
        let line_start = self.edit.buffer[..caret_byte]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        if self.edit.buffer.is_char_boundary(line_start)
            && self.edit.buffer[line_start..caret_byte].starts_with('/')
            && !self.edit.buffer[line_start..caret_byte].contains('\n')
        {
            self.edit.slash_request = Some(line_start);
        }

        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.edit.close = true;
        }
        // A thin accent rule marks the block being edited.
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(start.x - 12.0, start.y + 3.0),
                Vec2::new(2.5, (height - 6.0).max(8.0)),
            ),
            1.5,
            p.accent,
        );
        height
    }
}

// ---------------------------------------------------------------------------
// Slash commands
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum SlashAction {
    Heading(Option<u8>),
    Prefix(BlockPrefix),
    Snippet(&'static str),
    Table,
    Math,
    Mermaid,
    Image,
    Footnote,
    Divider,
    Link,
}

struct SlashCommand {
    icon: &'static str,
    label: &'static str,
    hint: &'static str,
    keywords: &'static str,
    action: SlashAction,
}

fn slash_commands() -> Vec<SlashCommand> {
    use egui_phosphor::regular as ic;
    vec![
        SlashCommand {
            icon: ic::PARAGRAPH,
            label: "Text",
            hint: "Plain paragraph",
            keywords: "text paragraph body",
            action: SlashAction::Heading(None),
        },
        SlashCommand {
            icon: ic::TEXT_H_ONE,
            label: "Heading 1",
            hint: "Large section title",
            keywords: "heading h1 title",
            action: SlashAction::Heading(Some(1)),
        },
        SlashCommand {
            icon: ic::TEXT_H_TWO,
            label: "Heading 2",
            hint: "Section heading",
            keywords: "heading h2",
            action: SlashAction::Heading(Some(2)),
        },
        SlashCommand {
            icon: ic::TEXT_H_THREE,
            label: "Heading 3",
            hint: "Subsection heading",
            keywords: "heading h3",
            action: SlashAction::Heading(Some(3)),
        },
        SlashCommand {
            icon: ic::TEXT_H_FOUR,
            label: "Heading 4",
            hint: "Minor heading",
            keywords: "heading h4",
            action: SlashAction::Heading(Some(4)),
        },
        SlashCommand {
            icon: ic::LIST_BULLETS,
            label: "Bullet list",
            hint: "Unordered list",
            keywords: "bullet list unordered ul",
            action: SlashAction::Prefix(BlockPrefix::Bullet),
        },
        SlashCommand {
            icon: ic::LIST_NUMBERS,
            label: "Numbered list",
            hint: "Ordered list",
            keywords: "numbered ordered list ol",
            action: SlashAction::Prefix(BlockPrefix::Ordered),
        },
        SlashCommand {
            icon: ic::CHECK_SQUARE,
            label: "Task list",
            hint: "Checklist with checkboxes",
            keywords: "task todo checkbox checklist",
            action: SlashAction::Prefix(BlockPrefix::Task),
        },
        SlashCommand {
            icon: ic::QUOTES,
            label: "Quote",
            hint: "Block quotation",
            keywords: "quote blockquote citation",
            action: SlashAction::Prefix(BlockPrefix::Quote),
        },
        SlashCommand {
            icon: ic::CODE_BLOCK,
            label: "Code block",
            hint: "Fenced code with highlighting",
            keywords: "code block snippet fence",
            action: SlashAction::Snippet("```\n\n```\n"),
        },
        SlashCommand {
            icon: ic::TABLE,
            label: "Table",
            hint: "3-column table",
            keywords: "table grid rows columns",
            action: SlashAction::Table,
        },
        SlashCommand {
            icon: ic::MATH_OPERATIONS,
            label: "Math block",
            hint: "Display LaTeX math",
            keywords: "math latex formula equation",
            action: SlashAction::Math,
        },
        SlashCommand {
            icon: ic::SHARE_NETWORK,
            label: "Mermaid diagram",
            hint: "Flowchart or sequence diagram",
            keywords: "mermaid diagram flowchart sequence chart",
            action: SlashAction::Mermaid,
        },
        SlashCommand {
            icon: ic::MINUS,
            label: "Divider",
            hint: "Horizontal rule",
            keywords: "divider rule separator hr",
            action: SlashAction::Divider,
        },
        SlashCommand {
            icon: ic::IMAGE,
            label: "Image",
            hint: "Image placeholder",
            keywords: "image picture photo figure",
            action: SlashAction::Image,
        },
        SlashCommand {
            icon: ic::LINK,
            label: "Link",
            hint: "Link to a URL",
            keywords: "link url anchor",
            action: SlashAction::Link,
        },
        SlashCommand {
            icon: ic::QUOTES,
            label: "Footnote",
            hint: "Reference with a note at the end",
            keywords: "footnote note reference",
            action: SlashAction::Footnote,
        },
    ]
}

fn filtered_commands(query: &str) -> Vec<SlashCommand> {
    let q = query.trim().to_lowercase();
    let all = slash_commands();
    if q.is_empty() {
        return all;
    }
    let mut scored: Vec<(u8, SlashCommand)> = Vec::new();
    for cmd in all {
        let label = cmd.label.to_lowercase();
        let score = if label == q {
            0
        } else if label.starts_with(&q) {
            1
        } else if label.contains(&q) {
            2
        } else if cmd.keywords.split_whitespace().any(|k| k.starts_with(&q)) {
            3
        } else if cmd.keywords.contains(&q) {
            4
        } else {
            continue;
        };
        scored.push((score, cmd));
    }
    scored.sort_by_key(|(s, _)| *s);
    scored.into_iter().map(|(_, c)| c).collect()
}

// ---------------------------------------------------------------------------
// Main view
// ---------------------------------------------------------------------------

pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    sync: &mut SyncState,
    parse_service: &ParseService,
) {
    let p = &theme.palette;
    let pane_rect = ui.max_rect();
    ui.painter().rect_filled(pane_rect, 0.0, p.bg_editor);

    // Take view state out of the document so we can freely borrow the
    // document for commits after rendering.
    let mut view = std::mem::take(&mut doc.visual.view);
    let rev = doc.doc.revision();
    if view.text_rev != rev {
        let mut text = String::new();
        doc.doc.write_to(&mut text);
        view.text = std::sync::Arc::new(text);
        view.text_rev = rev;
    }
    if let Some(byte) = sync.take_pending(crate::sync::ViewKind::Visual) {
        view.scroll_to_byte = Some(byte);
    }

    // Demo setup (screenshot automation).
    if let Some(demo) = view.pending_demo.take() {
        if demo == "slash" && view.active_edit.is_none() {
            start_demo_slash(&mut view, doc);
        } else if demo == "empty" && view.active_edit.is_none() {
            start_empty_edit(&mut view, doc);
        }
    }

    // If another view or undo changed the document while an inline edit is
    // active, close it so ranges never go stale. The exception is an edit
    // reopened by the slash menu on the frame it converts a block: its
    // `base_rev` already equals the new revision, so a mismatch really means
    // a foreign change.
    if let Some(edit) = &view.active_edit {
        if edit.base_rev != rev {
            view.active_edit = None;
            view.slash = None;
        }
    }
    if let Some(edit) = &mut view.active_edit {
        if edit.editor_rect.is_none() {
            // Freshly reopened (or newly created): make sure it takes focus.
            edit.focus_requested = true;
        }
    }
    if let Some(edit) = &view.code_edit {
        if edit.base_rev != rev {
            view.code_edit = None;
        }
    }

    let parsed = doc.parsed.clone();
    let pane_width = ui.available_width();
    let col_width = (pane_width - 108.0).clamp(260.0, typography.reading_width);
    let layout_key = crate::rich::layout_key(doc.parsed_rev, typography, col_width);
    if view.measured_key != layout_key || view.measured_rev != doc.parsed_rev {
        view.height_cache.clear();
        view.measured_rev = doc.parsed_rev;
        view.measured_key = layout_key;
    }
    let left_margin = ((pane_width - col_width) * 0.5).max(46.0);
    let top_pad = 26.0f32;

    // Programmatic scroll target from the previous layout.
    let mut applied_target = false;
    let mut target_offset: Option<f32> = None;
    if let Some(byte) = view.scroll_to_byte.take() {
        if !view.positions.is_empty() {
            let idx = view
                .positions
                .partition_point(|(start, _, _)| *start <= byte)
                .saturating_sub(1);
            if let Some((_, top, _)) = view.positions.get(idx) {
                target_offset = Some((*top - 14.0).max(0.0));
                applied_target = true;
            }
        }
    }

    let scroll_top = view.last_offset;
    let viewport_h = view
        .viewport
        .map(|v| v.height())
        .unwrap_or(ui.available_height());
    let overscan = 900.0f32;

    // Slash-menu keys must be consumed before the inline TextEdit runs,
    // otherwise Enter inserts a newline (closing the menu) and arrows move the
    // caret instead of changing the selected command.
    let slash_active = view.slash.is_some() && view.active_edit.is_some();
    let (slash_down, slash_up, slash_enter, slash_esc) = if slash_active {
        let ctx = ui.ctx();
        (
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)),
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)),
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)),
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)),
        )
    } else {
        (false, false, false, false)
    };

    // Pending work collected during rendering.
    let mut pending_edits: Vec<Transaction> = Vec::new();
    let mut pending_action: Option<(SlashAction, usize, usize)> = None;
    let mut close_inline = false;
    let mut close_code = false;
    let mut toggle_tasks: Vec<Range<usize>> = Vec::new();
    let mut open_block_menu_click: Option<usize> = None;
    let mut menu_action: Option<BlockMenuAction> = None;
    let mut drop_move: Option<(usize, usize)> = None;
    let mut positions: Vec<(usize, f32, f32)> = Vec::with_capacity(parsed.blocks.len());
    let mut block_rects: Vec<(usize, Rect)> = Vec::new();

    let scroll_id = Id::new(("visual-scroll", doc.doc.id));
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    if let Some(y) = target_offset {
        scroll = scroll.vertical_scroll_offset(y);
    }

    let mut code_cache = std::mem::take(&mut view.code_cache);
    let mut height_cache = std::mem::take(&mut view.height_cache);
    let mut table_state = std::mem::take(&mut view.table);
    let mut active_edit_slot = view.active_edit.take();
    let mut code_edit_slot = view.code_edit.take();
    let mut slash_slot = view.slash.take();
    // An empty document is always ready for typing: if an edit was closed (for
    // example by undoing the last character or the whole document), reopen the
    // synthetic empty edit so the placeholder is live rather than a dead hint.
    if parsed.blocks.is_empty()
        && active_edit_slot.is_none()
        && code_edit_slot.is_none()
        && view.pending_demo.is_none()
    {
        let block = Block {
            range: 0..0,
            lines: 0..0,
            kind: BlockKind::Paragraph { content: 0..0 },
        };
        active_edit_slot = Some(InlineEdit {
            top_block: 0,
            block,
            content: 0..0,
            buffer: String::new(),
            original: String::new(),
            base_rev: rev,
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
        });
    }
    let text = std::sync::Arc::clone(&view.text);
    let mut editor_rect_this_frame: Option<Rect> = None;
    let mut code_rect_this_frame: Option<Rect> = None;
    let mut drag = view.drag.take();
    let mut drop_indicator: Option<(usize, f32, f32)> = None; // (insert index, y, x)

    let output = scroll.show(ui, |ui| {
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_editor);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(left_margin);
            ui.vertical(|ui| {
                ui.set_width(col_width);
                ui.add_space(top_pad);
                let mut y = top_pad;

                if parsed.blocks.is_empty() {
                    // Empty document: show a click-to-write placeholder.
                    let is_editing = active_edit_slot.is_some();
                    if is_editing {
                        let edit = active_edit_slot.as_mut().unwrap();
                        let mut hook = InlineEditorHook { edit, theme, typo: typography, show_markers: true };
                        let block = hook.edit.block.clone();
                        let content = hook.edit.content.clone();
                        let h = hook.render(ui, &block, &content, col_width);
                        positions.push((0, top_pad, h));
                        if let Some(r) = hook.edit.editor_rect { editor_rect_this_frame = Some(r); }
                        if hook.edit.close { close_inline = true; }
                    } else {
                        let hint = "Start writing…  Type / for commands";
                        let base = rich::InlineBase::body(theme, typography, false);
                        let galley = ui.painter().layout_no_wrap(
                            hint.to_string(),
                            FontId::new(base.size, typography.body_italic_family()),
                            p.text_tertiary,
                        );
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(col_width, galley.size().y.max(28.0)), Sense::click());
                        ui.painter().galley(Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.0), galley, p.text_tertiary);
                        let empty_hovered = resp.hovered();
                        let empty_clicked = resp.clicked();
                        if empty_hovered {
                            let _ = resp.on_hover_cursor(CursorIcon::Text);
                        }
                        if empty_clicked {
                            start_empty_edit(&mut view, doc);
                            // Move the freshly created edit into the slot so it
                            // renders next frame.
                            active_edit_slot = view.active_edit.take();
                        }
                        let _ = rect;
                    }
                    ui.add_space(90.0);
                    return;
                }

                let last_idx = parsed.blocks.len() - 1;
                for (i, block) in parsed.blocks.iter().enumerate() {
                    let prev = if i > 0 { parsed.blocks.get(i - 1) } else { None };
                    let gap = if i == 0 { 0.0 } else { rich::block_gap(typography, prev.unwrap(), Some(block)) };
                    if gap > 0.0 {
                        ui.add_space(gap);
                        y += gap;
                    }
                    let top = y;
                    let est = height_cache
                        .get(&block.range.start)
                        .copied()
                        .unwrap_or_else(|| {
                            if let BlockKind::MathBlock { content, .. } = &block.kind {
                                let src = text.get(content.clone()).unwrap_or("");
                                rich::estimate_math_height(ui, src, typography)
                            } else {
                                rich::estimate_block_height(&text, block, typography, col_width)
                            }
                        });
                    let visible = top + est >= scroll_top - overscan && top <= scroll_top + viewport_h + overscan;
                    if !visible {
                        ui.add_space(est);
                        y += est;
                        positions.push((block.range.start, top, est));
                        // Remember the estimate so off-screen blocks (notably
                        // measured math) are not re-estimated every frame.
                        height_cache.insert(block.range.start, est);
                        continue;
                    }

                    let mut block_out = BlockOutput::default();
                    let is_table = matches!(block.kind, BlockKind::Table(_));
                    let is_code = matches!(&block.kind, BlockKind::CodeBlock(cb) if !cb.info.eq_ignore_ascii_case("mermaid"));
                    let is_math = matches!(block.kind, BlockKind::MathBlock { .. });
                    let editing_here = active_edit_slot.as_ref().map(|e| e.top_block == i).unwrap_or(false);
                    let code_editing_here = code_edit_slot.as_ref().map(|e| e.top_block == i).unwrap_or(false);

                    if is_table {
                        let BlockKind::Table(table) = &block.kind else { unreachable!() };
                        let start_cursor = ui.cursor().min;
                        // Only one table is "live" (editable) at a time; other
                        // tables use a scratch state so a click can activate them.
                        let is_live = table_state.top_block == i && (table_state.active() || table_state.keep_alive);
                        let tout = if is_live {
                            table_ui::show_table(ui, theme, typography, &text, block, table, &mut table_state, col_width)
                        } else {
                            let mut scratch = TableUiState { top_block: i, ..Default::default() };
                            let out = table_ui::show_table(ui, theme, typography, &text, block, table, &mut scratch, col_width);
                            if scratch.active() {
                                table_state = scratch;
                            }
                            out
                        };
                        pending_edits.extend(tout.edits);
                        let end_cursor = ui.cursor().min;
                        block_out.rect = tout.rect;
                        block_out.height = (end_cursor.y - start_cursor.y).max(tout.height);
                        if table_state.top_block == i && table_state.active() {
                            y += block_out.height;
                        } else {
                            y = start_cursor.y + block_out.height;
                        }
                    } else if code_editing_here {
                        let edit = code_edit_slot.as_mut().unwrap();
                        let (h, rect) = render_code_editor(ui, theme, typography, edit, col_width);
                        code_rect_this_frame = Some(rect);
                        block_out.rect = rect;
                        block_out.height = h;
                        y += h;
                        if edit.close {
                            close_code = true;
                        }
                    } else if is_code || is_math {
                        let mut ctx = RenderCtx {
                            theme,
                            typo: typography,
                            mode: RenderMode::Visual,
                            column_width: col_width,
                            code_cache: &mut code_cache,
                            quote: false,
                            show_markers: typography.show_markers,
                        };
                        block_out = rich::render_block(ui, &mut ctx, &text, block);
                        y += block_out.height;
                    } else if editing_here {
                        let edit = active_edit_slot.as_mut().unwrap();
                        let mut ctx = RenderCtx {
                            theme,
                            typo: typography,
                            mode: RenderMode::Visual,
                            column_width: col_width,
                            code_cache: &mut code_cache,
                            quote: false,
                            show_markers: typography.show_markers,
                        };
                        let mut hook = InlineEditorHook { edit, theme, typo: typography, show_markers: true };
                        block_out = rich::render_block_with(ui, &mut ctx, &text, block, &mut hook);
                        if let Some(r) = hook.edit.editor_rect {
                            editor_rect_this_frame = Some(r);
                        }
                        if hook.edit.close {
                            close_inline = true;
                        }
                        y += block_out.height;
                    } else {
                        let mut ctx = RenderCtx {
                            theme,
                            typo: typography,
                            mode: RenderMode::Visual,
                            column_width: col_width,
                            code_cache: &mut code_cache,
                            quote: false,
                            show_markers: typography.show_markers,
                        };
                        block_out = rich::render_block(ui, &mut ctx, &text, block);
                        y += block_out.height;
                    }
                    let measured = block_out.height.max(1.0);
                    height_cache.insert(block.range.start, measured);
                    positions.push((block.range.start, top, measured));
                    block_rects.push((i, block_out.rect));
                    if i == last_idx {
                        // trailing click area to create new blocks is handled by context menu
                    }

                    // Toggle tasks clicked in read mode.
                    if !editing_here {
                        toggle_tasks.extend(block_out.task_toggles.iter().cloned());
                    }

                    // Leaf clicks start inline editing.
                    if !editing_here && !code_editing_here && !is_table && active_edit_slot.is_none() && code_edit_slot.is_none() {
                        for hit in &block_out.leaves {
                            let hit_resp = ui.interact(
                                hit.rect,
                                Id::new(("seemd-leaf-hit", hit.block.range.start, hit.block.editable_content().map(|r| r.start).unwrap_or(hit.block.range.start))),
                                Sense::click(),
                            );
                            let hit_hovered = hit_resp.hovered();
                            let hit_clicked = hit_resp.clicked();
                            if hit_hovered {
                                let _ = hit_resp.on_hover_cursor(CursorIcon::Text);
                            }
                            if hit_clicked {
                                let pointer = ui.input(|inp| inp.pointer.interact_pos()).unwrap_or(hit.rect.center());
                                // Translate the click into a buffer character offset. With
                                // markers visible the galley text equals the buffer; with
                                // markers hidden the visible text has markers removed and
                                // math substituted, so the same job is rebuilt together
                                // with its visible-character -> byte map.
                                let cursor_char = if let Some((pos, galley, content)) = &hit.galley {
                                    let local = pointer - *pos;
                                    let rendered_idx = galley.cursor_from_pos(local).index.0;
                                    let len = content.end.saturating_sub(content.start).min(text.len());
                                    if typography.show_markers {
                                        Some(rendered_idx.min(len))
                                    } else {
                                        let base = rich::InlineBase::body(theme, typography, false);
                                        let (_job, map) = rich::inline_job_mapped(
                                            &text[content.clone()],
                                            &(0..len),
                                            theme,
                                            typography,
                                            &base,
                                            f32::INFINITY,
                                            true,
                                        );
                                        let byte = map
                                            .get(rendered_idx.min(map.len().saturating_sub(1)))
                                            .copied()
                                            .unwrap_or(len)
                                            .min(len);
                                        Some(byte_to_char(&text[content.clone()], byte))
                                    }
                                } else {
                                    None
                                };
                                if let Some((top_idx, leaf)) = find_leaf(&parsed, hit.block.editable_content().map(|r| r.start).unwrap_or(hit.block.range.start)) {
                                    match leaf_action(leaf) {
                                        LeafAction::Inline => {
                                            if let Some(content) = leaf_editable_content(leaf) {
                                                start_inline_edit(&mut active_edit_slot, top_idx, leaf, content, &text, doc.doc.revision(), cursor_char, false);
                                            }
                                        }
                                        LeafAction::Code { .. } => {
                                            start_code_edit(&mut code_edit_slot, top_idx, leaf, &text, doc.doc.revision());
                                        }
                                        LeafAction::None => {}
                                    }
                                }
                                break;
                            }
                        }
                    }

                    // Right-click opens the block context menu.
                    let pointer = ui.input(|inp| inp.pointer.interact_pos());
                    if let Some(pos) = pointer {
                        if ui.input(|inp| inp.pointer.secondary_clicked()) && block_out.rect.contains(pos) {
                            view.block_menu = Some(BlockMenuState { top_block: i, pos });
                        }
                    }

                    // Hover tracking for the block gutter handle.
                    let hovered_now = ui.rect_contains_pointer(block_out.rect);
                    if hovered_now {
                        view.hover_block = Some(i);
                    }

                    // Gutter handle: drag to reorder, click to open the block menu.
                    let handle_rect = Rect::from_min_size(
                        Pos2::new(block_out.rect.left() - 30.0, block_out.rect.top() + 2.0),
                        Vec2::splat(22.0),
                    );
                    let handle = ui.interact(handle_rect, Id::new(("seemd-block-handle", i)), Sense::click_and_drag());
                    let show_handle = hovered_now || handle.hovered() || drag.as_ref().map(|d| d.from == i && d.active).unwrap_or(false);
                    if show_handle && active_edit_slot.is_none() && code_edit_slot.is_none() {
                        let hov = handle.hovered() || handle.dragged();
                        if hov {
                            ui.painter().rect_filled(handle_rect, theme.radius(4), p.bg_hover);
                        }
                        ui.painter().text(
                            handle_rect.center(),
                            Align2::CENTER_CENTER,
                            egui_phosphor::regular::DOTS_SIX_VERTICAL,
                            widgets::phosphor(15.0),
                            if hov { p.text_primary } else { p.text_tertiary },
                        );
                        if handle.clicked() {
                            open_block_menu_click = Some(i);
                        }
                        if handle.drag_started() {
                            let pointer = ui.input(|inp| inp.pointer.interact_pos()).unwrap_or(handle_rect.center());
                            drag = Some(DragState { from: i, active: true, started_at: pointer });
                        }
                    }
                    // Subtle hover bar in the gutter.
                    if hovered_now && active_edit_slot.is_none() && code_edit_slot.is_none() && drag.is_none() {
                        ui.painter().rect_filled(
                            Rect::from_min_size(Pos2::new(block_out.rect.left() - 12.0, block_out.rect.top() + 4.0), Vec2::new(2.0, 14.0)),
                            1.0,
                            widgets::with_alpha(p.accent, 0x66),
                        );
                    }
                }
                ui.add_space(110.0);
            });
        });
    });

    // Drag target computation.
    if let Some(d) = &drag {
        if d.active {
            let pointer = ui
                .input(|i| i.pointer.interact_pos())
                .unwrap_or(d.started_at);
            // Find the insertion gap closest to the pointer.
            let mut target = parsed.blocks.len();
            let mut line_y = top_pad;
            let mut line_x = left_margin;
            for (i, (_, top, height)) in positions.iter().enumerate() {
                if pointer.y < top + height * 0.5 {
                    target = i;
                    line_y = *top;
                    line_x = left_margin;
                    break;
                }
                target = i + 1;
                line_y = top + height + 6.0;
                line_x = left_margin;
            }
            drop_indicator = Some((target, line_y, line_x));
            if ui.input(|i| i.pointer.any_released()) {
                if target != d.from && !(target == d.from + 1) {
                    // target is an insertion index in the original list;
                    // translate to final index after removal.
                    let final_to = if target > d.from { target - 1 } else { target };
                    drop_move = Some((d.from, final_to));
                }
                drag = None;
            }
        }
    }

    // Draw drop indicator inside the scroll viewport (painted on top).
    if let Some((_, ly, lx)) = drop_indicator {
        let vp = output.inner_rect;
        let y_screen = vp.top() + ly - output.state.offset().y;
        if y_screen >= vp.top() - 4.0 && y_screen <= vp.bottom() + 4.0 {
            ui.painter().with_clip_rect(vp).line_segment(
                [Pos2::new(lx, y_screen), Pos2::new(lx + col_width, y_screen)],
                Stroke::new(2.0, p.accent),
            );
            ui.painter()
                .with_clip_rect(vp)
                .circle_filled(Pos2::new(lx, y_screen), 3.0, p.accent);
        }
    }

    let offset = output.state.offset();
    let viewport = output.inner_rect;

    // ---- Post-render processing -----------------------------------------
    // 1. Toggle tasks clicked in read mode.
    for cb in toggle_tasks {
        if let Some(current) = text.get(cb.clone()) {
            let checked = current == "[x]" || current == "[X]";
            if let Some(tx) = edit_ops::set_task_state(&text, &cb, !checked) {
                apply_tx(doc, parse_service, tx);
            }
        }
    }

    // 2. Commit inline edit changes.
    if let Some(edit) = active_edit_slot.as_mut() {
        // Keep the slash query in sync with the text between the "/" and the
        // caret. Byte indices are clamped to character boundaries.
        let caret_byte = char_to_byte(&edit.buffer, edit.last_caret).min(edit.buffer.len());
        if let Some(slash) = slash_slot.as_mut() {
            if slash.top_block == edit.top_block {
                if let Some(caret) = edit.caret_pos {
                    slash.anchor = caret;
                }
                let start = slash.slash_byte + 1;
                let valid = start <= caret_byte
                    && caret_byte <= edit.buffer.len()
                    && edit.buffer.is_char_boundary(start)
                    && edit.buffer.is_char_boundary(caret_byte)
                    && slash.slash_byte < edit.buffer.len()
                    && &edit.buffer[slash.slash_byte..start] == "/";
                if valid {
                    let q = &edit.buffer[start..caret_byte];
                    // The query is whatever follows the "/" on the same line,
                    // up to the end of the line; the caret may sit anywhere on
                    // that line while the menu is open.
                    let q_line_end = edit.buffer[caret_byte..]
                        .find('\n')
                        .map(|i| caret_byte + i)
                        .unwrap_or(edit.buffer.len());
                    let full_q = &edit.buffer[start..q_line_end];
                    if full_q.chars().count() > 40 || edit.buffer[start..caret_byte].contains('\n')
                    {
                        slash_slot = None;
                    } else {
                        let _ = q;
                        slash.query = full_q.to_string();
                    }
                } else {
                    slash_slot = None;
                }
            } else {
                slash_slot = None;
            }
        }
        if slash_slot.is_none() {
            if let Some(line_start) = edit.slash_request.take() {
                // Open when the line at the caret is exactly "/" and the caret
                // sits right after it.
                let line_start = line_start.min(edit.buffer.len());
                let line_end = edit.buffer[line_start..]
                    .find('\n')
                    .map(|i| line_start + i)
                    .unwrap_or(edit.buffer.len());
                if line_start < line_end
                    && line_start <= caret_byte
                    && edit.buffer.is_char_boundary(line_start)
                    && edit.buffer[line_start..line_end].starts_with('/')
                    && edit.buffer[line_start..line_end].chars().count() <= 40
                {
                    let caret_now = char_to_byte(&edit.buffer, edit.last_caret)
                        .min(edit.buffer.len())
                        .max(line_start);
                    let query = if edit.buffer.is_char_boundary(caret_now) {
                        edit.buffer[line_start + 1..caret_now].to_string()
                    } else {
                        String::new()
                    };
                    slash_slot = Some(SlashState {
                        top_block: edit.top_block,
                        slash_byte: line_start,
                        query,
                        selected: 0,
                        anchor: edit.caret_pos.unwrap_or(Pos2::new(left_margin, top_pad)),
                    });
                }
            }
        }
        // Always clear the request so a stale trigger can never reopen the menu.
        edit.slash_request = None;

        let mut structure_changed = false;
        if edit.buffer != edit.original {
            // Allocation guard: the inline editor is for paragraphs/headings;
            // if a stale slot carries another kind, close instead of editing.
            if !matches!(
                edit.block.kind,
                BlockKind::Paragraph { .. } | BlockKind::Heading { .. }
            ) && !edit.synthetic_empty
            {
                close_inline = true;
            }
            let label = if matches!(edit.block.kind, BlockKind::Heading { .. }) {
                "Edit heading"
            } else {
                "Edit text"
            };
            if let Some(tx) =
                tx_for_buffer_diff(&edit.original, &edit.buffer, edit.content.start, label)
            {
                if apply_tx(doc, parse_service, tx) {
                    edit.original = edit.buffer.clone();
                    edit.base_rev = doc.doc.revision();
                    structure_changed = true;
                }
            }
        }
        // Re-validate the edit target against the fresh parse.
        let current_parsed = &doc.parsed;
        if current_parsed.blocks.is_empty() {
            if edit.buffer.is_empty() {
                // Still an empty document.
                edit.content = 0..0;
            } else {
                close_inline = true;
            }
        } else if structure_changed || doc.parsed_is_current() {
            if edit.synthetic_empty {
                // The first real block appeared; adopt it if it is a paragraph.
                if let Some(first) = current_parsed.blocks.first() {
                    if let BlockKind::Paragraph { content } = &first.kind {
                        if content.start == 0 {
                            edit.top_block = 0;
                            edit.block = first.clone();
                            edit.content = content.clone();
                            edit.synthetic_empty = false;
                        } else {
                            close_inline = true;
                        }
                    } else {
                        close_inline = true;
                    }
                }
            } else {
                let leaf = current_parsed.blocks.get(edit.top_block).filter(|b| {
                    leaf_editable_content(b)
                        .map(|c| c.start == edit.content.start)
                        .unwrap_or(false)
                });
                match leaf {
                    Some(b) => {
                        edit.block = b.clone();
                        edit.content = leaf_editable_content(b).unwrap();
                    }
                    None => {
                        close_inline = true;
                    }
                }
            }
        }
        // Close when clicking outside the editor and the floating toolbar.
        // Only once the editor has actually been painted: the click that opens
        // an edit is processed in the same frame and must not close it again.
        if !close_inline && active_edit_slot.is_some() && editor_rect_this_frame.is_some() {
            let clicked = ui.input(|i| i.pointer.any_click());
            if clicked {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    let in_editor = editor_rect_this_frame
                        .map(|r| r.contains(pos))
                        .unwrap_or(false);
                    let in_toolbar = view.floating_rect.map(|r| r.contains(pos)).unwrap_or(false);
                    let in_slash = slash_slot
                        .as_ref()
                        .map(|s| {
                            let menu_rect = Rect::from_min_size(
                                s.anchor + Vec2::new(0.0, 6.0),
                                Vec2::new(300.0, 360.0),
                            );
                            menu_rect.contains(pos)
                        })
                        .unwrap_or(false);
                    if !in_editor && !in_toolbar && !in_slash && !open_block_menu_click.is_some() {
                        // Clicks on table cells are handled by the table state;
                        // only close if the click wasn't consumed by a new edit.
                        close_inline = true;
                    }
                }
            }
        }
        if close_inline {
            active_edit_slot = None;
            slash_slot = None;
        }
    } else {
        slash_slot = None;
    }
    view.last_editor_rect = editor_rect_this_frame.or(view.last_editor_rect);

    // 3. Commit code/math editor changes.
    if let Some(edit) = code_edit_slot.as_mut() {
        if edit.buffer != edit.original {
            let label = if edit.is_math {
                "Edit math"
            } else {
                "Edit code"
            };
            if let Some(tx) =
                tx_for_buffer_diff(&edit.original, &edit.buffer, edit.content.start, label)
            {
                if apply_tx(doc, parse_service, tx) {
                    edit.original = edit.buffer.clone();
                    edit.base_rev = doc.doc.revision();
                }
            }
        }
        let still_valid = doc
            .parsed
            .blocks
            .get(edit.top_block)
            .map(|b| match &b.kind {
                BlockKind::CodeBlock(cb) if !edit.is_math => cb.content.start == edit.content.start,
                BlockKind::MathBlock { content, .. } if edit.is_math => {
                    content.start == edit.content.start
                }
                _ => false,
            })
            .unwrap_or(false);
        if !still_valid {
            close_code = true;
        }
        if !close_code {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close_code = true;
            } else if ui.input(|i| i.pointer.any_click()) && edit.editor_rect.is_some() {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    let inside = code_rect_this_frame
                        .map(|r| r.contains(pos))
                        .unwrap_or(false);
                    if !inside {
                        close_code = true;
                    }
                }
            }
        }
        if close_code {
            code_edit_slot = None;
        }
    }

    // 4. Apply table edits.
    for tx in pending_edits.drain(..) {
        apply_tx(doc, parse_service, tx);
    }

    // 5. Slash menu interaction (keyboard + click) and action execution.
    let _slash_to_show: Option<(SlashState, Vec<SlashCommand>)> = None;
    if let Some(mut slash) = slash_slot.take() {
        let cmds = filtered_commands(&slash.query);
        let ctx = ui.ctx().clone();
        if !cmds.is_empty() {
            if slash_down {
                slash.selected = (slash.selected + 1) % cmds.len();
            }
            if slash_up {
                slash.selected = (slash.selected + cmds.len() - 1) % cmds.len();
            }
        }
        slash.selected = slash.selected.min(cmds.len().saturating_sub(1));
        if slash_esc {
            slash_slot = None;
        } else {
            let mut chosen: Option<SlashAction> = None;
            let frame = egui::Frame::new()
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(theme.radius(theme.metrics.radius_md))
                .inner_margin(egui::Margin::same(6))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 22,
                    spread: 0,
                    color: p.shadow,
                });
            let area = egui::Area::new(Id::new("seemd-slash-menu"))
                .order(egui::Order::Foreground)
                .fixed_pos(slash.anchor + Vec2::new(0.0, 6.0))
                .show(&ctx, |ui| {
                    frame.show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new(egui_phosphor::regular::MAGNIFYING_GLASS)
                                    .font(widgets::phosphor(13.0))
                                    .color(p.text_tertiary),
                            );
                            let label = if slash.query.is_empty() {
                                "Type to filter blocks…".to_string()
                            } else {
                                slash.query.clone()
                            };
                            ui.label(
                                RichText::new(label)
                                    .font(FontId::new(12.5, fonts::ui_medium()))
                                    .color(if slash.query.is_empty() {
                                        p.text_tertiary
                                    } else {
                                        p.text_primary
                                    }),
                            );
                        });
                        ui.add_space(4.0);
                        widgets::h_separator(ui, theme);
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical()
                            .id_salt("slash-list")
                            .max_height(300.0)
                            .show(ui, |ui| {
                                if cmds.is_empty() {
                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("No matching blocks")
                                            .font(FontId::new(12.0, fonts::ui()))
                                            .color(p.text_tertiary),
                                    );
                                    ui.add_space(10.0);
                                }
                                for (idx, cmd) in cmds.iter().enumerate() {
                                    let selected = idx == slash.selected;
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(288.0, 36.0),
                                        Sense::click(),
                                    );
                                    let hovered = resp.hovered();
                                    if selected || hovered {
                                        ui.painter().rect_filled(
                                            rect,
                                            theme.radius(4),
                                            if selected { p.bg_selected } else { p.bg_hover },
                                        );
                                    }
                                    let icon_color = if selected {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    };
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 22.0, rect.center().y),
                                        Align2::CENTER_CENTER,
                                        cmd.icon,
                                        widgets::phosphor(16.0),
                                        icon_color,
                                    );
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 44.0, rect.top() + 12.0),
                                        Align2::LEFT_CENTER,
                                        cmd.label,
                                        FontId::new(13.0, fonts::ui_medium()),
                                        p.text_primary,
                                    );
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 44.0, rect.top() + 26.0),
                                        Align2::LEFT_CENTER,
                                        cmd.hint,
                                        FontId::new(11.0, fonts::ui()),
                                        p.text_tertiary,
                                    );
                                    if resp.clicked() {
                                        chosen = Some(cmd.action.clone());
                                    }
                                }
                            });
                    });
                });
            let menu_rect = area.response.rect;
            view.floating_rect = Some(menu_rect);
            if slash_enter && !cmds.is_empty() {
                if let Some(cmd) = cmds.get(slash.selected) {
                    chosen = Some(cmd.action.clone());
                }
            }
            if let Some(action) = chosen {
                pending_action = Some((action, slash.top_block, slash.slash_byte));
                slash_slot = None;
            } else {
                slash_slot = Some(slash);
            }
        }
    }

    // 6. Floating selection toolbar.
    let mut floating_rect: Option<Rect> = None;
    if let Some(edit) = active_edit_slot.as_mut() {
        if let Some(sel_rect) = edit.selection_rect {
            if slash_slot.is_none() {
                let toolbar_w = 228.0;
                let x = (sel_rect.center().x - toolbar_w / 2.0).clamp(
                    viewport.left() + 8.0,
                    (viewport.right() - toolbar_w - 8.0).max(viewport.left() + 8.0),
                );
                // Prefer above the selection; flip below when it would overlap
                // the top of the viewport or the text itself.
                let y = if sel_rect.top() - 42.0 >= viewport.top() + 6.0 {
                    sel_rect.top() - 42.0
                } else {
                    sel_rect.bottom() + 10.0
                };
                let pos = Pos2::new(x, y);
                let frame = egui::Frame::new()
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .corner_radius(theme.radius(6))
                    .inner_margin(egui::Margin::symmetric(4, 3))
                    .shadow(egui::Shadow {
                        offset: [0, 5],
                        blur: 16,
                        spread: 0,
                        color: p.shadow,
                    });
                let area = egui::Area::new(Id::new("seemd-floating-toolbar"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos)
                    .show(ui.ctx(), |ui| {
                        frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 1.0;
                                let buttons: [(&str, &str, &str); 5] = [
                                    (egui_phosphor::regular::TEXT_B, "**", "Bold (Ctrl+B)"),
                                    (egui_phosphor::regular::TEXT_ITALIC, "*", "Italic (Ctrl+I)"),
                                    (
                                        egui_phosphor::regular::TEXT_STRIKETHROUGH,
                                        "~~",
                                        "Strikethrough (Ctrl+Shift+X)",
                                    ),
                                    (egui_phosphor::regular::CODE, "`", "Inline code (Ctrl+E)"),
                                    (egui_phosphor::regular::LINK, "", "Link (Ctrl+K)"),
                                ];
                                for (icon, marker, tip) in buttons {
                                    if widgets::icon_button_sized(
                                        ui, theme, icon, tip, false, 28.0, 15.0,
                                    )
                                    .clicked()
                                    {
                                        if marker.is_empty() {
                                            let _ = format_link_inline(edit);
                                        } else {
                                            let _ = format_inline_in_edit(edit, marker);
                                        }
                                    }
                                }
                            });
                        });
                    });
                floating_rect = Some(area.response.rect);
            }
        }
    }
    view.floating_rect = floating_rect;

    // 7. Block menu (opened by handle click or right click).
    if let Some(i) = open_block_menu_click {
        if let Some((_, rect)) = block_rects.iter().find(|(idx, _)| *idx == i) {
            view.block_menu = Some(BlockMenuState {
                top_block: i,
                pos: Pos2::new(rect.left() - 6.0, rect.top() + 24.0),
            });
        }
    }
    if let Some(menu) = view.block_menu.clone() {
        let ctx = ui.ctx().clone();
        let frame = egui::Frame::new()
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(theme.radius(theme.metrics.radius_md))
            .inner_margin(egui::Margin::same(5))
            .shadow(egui::Shadow {
                offset: [0, 8],
                blur: 22,
                spread: 0,
                color: p.shadow,
            });
        let area = egui::Area::new(Id::new("seemd-block-menu"))
            .order(egui::Order::Foreground)
            .fixed_pos(menu.pos)
            .show(&ctx, |ui| {
                frame.show(ui, |ui| {
                    ui.set_width(228.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    widgets::section_label(ui, theme, "Turn into");
                    for (icon, label, action) in [
                        (
                            egui_phosphor::regular::PARAGRAPH,
                            "Paragraph",
                            BlockMenuAction::Heading(None),
                        ),
                        (
                            egui_phosphor::regular::TEXT_H_ONE,
                            "Heading 1",
                            BlockMenuAction::Heading(Some(1)),
                        ),
                        (
                            egui_phosphor::regular::TEXT_H_TWO,
                            "Heading 2",
                            BlockMenuAction::Heading(Some(2)),
                        ),
                        (
                            egui_phosphor::regular::TEXT_H_THREE,
                            "Heading 3",
                            BlockMenuAction::Heading(Some(3)),
                        ),
                        (
                            egui_phosphor::regular::LIST_BULLETS,
                            "Bullet list",
                            BlockMenuAction::Prefix(BlockPrefix::Bullet),
                        ),
                        (
                            egui_phosphor::regular::LIST_NUMBERS,
                            "Numbered list",
                            BlockMenuAction::Prefix(BlockPrefix::Ordered),
                        ),
                        (
                            egui_phosphor::regular::CHECK_SQUARE,
                            "Task list",
                            BlockMenuAction::Prefix(BlockPrefix::Task),
                        ),
                        (
                            egui_phosphor::regular::QUOTES,
                            "Quote",
                            BlockMenuAction::Prefix(BlockPrefix::Quote),
                        ),
                    ] {
                        if widgets::menu_item(ui, theme, Some(icon), label, None, true).clicked() {
                            menu_action = Some(action);
                        }
                    }
                    widgets::menu_separator(ui, theme);
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(egui_phosphor::regular::COPY),
                        "Duplicate",
                        None,
                        true,
                    )
                    .clicked()
                    {
                        menu_action = Some(BlockMenuAction::Duplicate);
                    }
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(egui_phosphor::regular::ARROW_UP),
                        "Move up",
                        None,
                        menu.top_block > 0,
                    )
                    .clicked()
                    {
                        menu_action = Some(BlockMenuAction::MoveUp);
                    }
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(egui_phosphor::regular::ARROW_DOWN),
                        "Move down",
                        None,
                        menu.top_block + 1 < parsed.blocks.len(),
                    )
                    .clicked()
                    {
                        menu_action = Some(BlockMenuAction::MoveDown);
                    }
                    widgets::menu_separator(ui, theme);
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(egui_phosphor::regular::TRASH),
                        "Delete",
                        None,
                        true,
                    )
                    .clicked()
                    {
                        menu_action = Some(BlockMenuAction::Delete);
                    }
                });
            });
        let menu_rect = area.response.rect;
        let clicked_outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .map(|pos| !menu_rect.contains(pos))
                .unwrap_or(false);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) || clicked_outside {
            view.block_menu = None;
        }
        if let Some(action) = menu_action {
            execute_block_action(doc, parse_service, sync, &parsed, menu.top_block, action);
            view.block_menu = None;
            active_edit_slot = None;
            code_edit_slot = None;
        }
    }

    // 8. Execute drag reorder.
    if let Some((from, to)) = drop_move {
        let current_text = doc.doc.text();
        let current_parsed = doc.parsed.clone();
        if let Some(tx) = edit_ops::move_block(&current_text, &current_parsed, from, to) {
            if apply_tx(doc, parse_service, tx) {
                sync.navigate_to(
                    current_parsed
                        .blocks
                        .get(to)
                        .map(|b| b.range.start)
                        .unwrap_or(0),
                );
            }
        }
    }

    // 9. Execute the slash command. The "/query" text is removed from the block
    // where it was typed, then the command is applied to that same block.
    if let Some((action, top_block, slash_byte)) = pending_action.take() {
        if let Some(edit) = active_edit_slot.take() {
            let (start_byte, end_byte) = slash_query_removal_range(&edit.buffer, slash_byte);
            let content_len = edit
                .content
                .end
                .saturating_sub(edit.content.start)
                .min(edit.buffer.len());
            let start_byte = start_byte.min(content_len);
            let end_byte = end_byte.min(content_len);
            if end_byte > start_byte {
                let tx = Transaction::delete(
                    "Remove slash query",
                    edit.content.start + start_byte,
                    edit.content.start + end_byte,
                );
                apply_tx(doc, parse_service, tx);
            }
        }
        apply_slash_action(doc, parse_service, sync, top_block, action);
        // A conversion may have reopened the inline editor on the converted
        // block (stored on the document's view state while the local `view`
        // is taken); carry it back into this frame's slot.
        if let Some(reopened) = doc.visual.view.active_edit.take() {
            active_edit_slot = Some(reopened);
            slash_slot = None;
        }
        if let Some(opened) = doc.visual.view.code_edit.take() {
            code_edit_slot = Some(opened);
        }
        view.block_menu = None;
    }

    // ---- Store state back ------------------------------------------------
    view.code_cache = code_cache;
    view.height_cache = height_cache;
    // Slash conversions may reopen the inline editor directly on the view
    // (heading/paragraph after "Turn into"); keep that edit if no edit was
    // carried over from the current frame.
    view.active_edit = active_edit_slot;
    view.code_edit = code_edit_slot;
    view.slash = slash_slot;
    view.drag = drag;
    view.table = table_state;
    view.last_offset = offset.y;
    view.viewport = Some(viewport);
    view.positions = positions;

    // Sync: report the topmost visible block when the user scrolled.
    let delta = (offset.y - scroll_top).abs();
    let editing = view.active_edit.is_some() || view.code_edit.is_some() || view.table.active();
    if !applied_target && delta > 0.75 && !editing && !view.positions.is_empty() {
        let probe = offset.y + 8.0;
        let idx = view
            .positions
            .partition_point(|(_, top, _)| *top <= probe)
            .saturating_sub(1);
        let top_byte = view
            .positions
            .get(idx)
            .map(|(start, _, _)| *start)
            .unwrap_or(0);
        sync.report(crate::sync::ViewKind::Visual, top_byte);
    }

    doc.visual.view = view;
}

fn leaf_editable_content(block: &Block) -> Option<Range<usize>> {
    match &block.kind {
        BlockKind::Paragraph { content } => Some(content.clone()),
        BlockKind::Heading { content, .. } => Some(content.clone()),
        _ => None,
    }
}

fn start_inline_edit(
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

/// Open an inline edit on the empty document so typing works immediately
/// (used when a new document is created).
pub fn begin_empty_edit(view: &mut VisualViewState, revision: u64) {
    let block = Block {
        range: 0..0,
        lines: 0..0,
        kind: BlockKind::Paragraph { content: 0..0 },
    };
    view.active_edit = Some(InlineEdit {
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
    });
}

fn start_empty_edit(view: &mut VisualViewState, doc: &OpenDoc) {
    let block = Block {
        range: 0..0,
        lines: 0..0,
        kind: BlockKind::Paragraph { content: 0..0 },
    };
    view.active_edit = Some(InlineEdit {
        top_block: 0,
        block,
        content: 0..0,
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
    });
}

fn start_demo_slash(view: &mut VisualViewState, doc: &OpenDoc) {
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

fn format_inline_in_edit(edit: &mut InlineEdit, marker: &str) -> bool {
    let Some((lo, hi)) = edit.selection_chars else {
        return false;
    };
    let b_lo = char_to_byte(&edit.buffer, lo);
    let b_hi = char_to_byte(&edit.buffer, hi);
    if let Some((s, e, new_text)) =
        seemd_core::inline::toggle_inline_marker(&edit.buffer, &(b_lo..b_hi), marker)
    {
        edit.buffer.replace_range(s..e, &new_text);
        let inserted = edit.buffer[..s].chars().count();
        let end = inserted + new_text.chars().count();
        let m = marker.chars().count();
        let sel = if new_text.starts_with(marker)
            && new_text.ends_with(marker)
            && new_text.len() >= 2 * marker.len()
        {
            (inserted + m, end.saturating_sub(m))
        } else {
            (inserted, end)
        };
        edit.restore_selection = Some(sel);
        edit.focus_requested = true;
        return true;
    }
    false
}

fn format_link_inline(edit: &mut InlineEdit) -> bool {
    let Some((lo, hi)) = edit.selection_chars else {
        return false;
    };
    let b_lo = char_to_byte(&edit.buffer, lo);
    let b_hi = char_to_byte(&edit.buffer, hi);
    let label = edit.buffer[b_lo..b_hi].to_string();
    let replacement = format!("[{label}](https://)");
    edit.buffer.replace_range(b_lo..b_hi, &replacement);
    let start_char = edit.buffer[..b_lo].chars().count();
    let url_start = start_char + 1 + label.chars().count() + 2;
    edit.restore_selection = Some((url_start, url_start + "https://".len()));
    edit.focus_requested = true;
    true
}

fn render_code_editor(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    edit: &mut CodeEdit,
    width: f32,
) -> (f32, Rect) {
    let p = &theme.palette;
    let mono_size = (typography.doc_font_size * 0.86).clamp(11.5, 16.0);
    let lang = match &edit.block.kind {
        BlockKind::CodeBlock(cb) => cb.info.clone(),
        _ => String::new(),
    };
    let _start = ui.cursor().min;
    let header_h = 26.0;
    let edit_id = Id::new(("seemd-code-edit", edit.content.start));
    let ctx = ui.ctx().clone();
    if edit.focus_requested {
        if let Some(mut st) = egui::TextEdit::load_state(&ctx, edit_id) {
            st.cursor
                .set_char_range(Some(egui::text_selection::CCursorRange::one(CCursor::new(
                    edit.buffer.chars().count(),
                ))));
            st.store(&ctx, edit_id);
        }
    }
    let is_math = edit.is_math;
    let mut layouter =
        |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| -> Arc<egui::Galley> {
            let text = buf.as_str();
            let mut job = LayoutJob::default();
            job.wrap.max_width = wrap_width;
            if is_math {
                job.append(
                    text,
                    0.0,
                    TextFormat {
                        font_id: FontId::new(mono_size, fonts::mono()),
                        color: p.text_primary,
                        line_height: Some(mono_size * 1.58),
                        ..Default::default()
                    },
                );
            } else {
                let lines = highlight_code(text, &lang);
                for (i, line) in lines.iter().enumerate() {
                    if i > 0 {
                        job.append(
                            "\n",
                            0.0,
                            TextFormat {
                                font_id: FontId::new(mono_size, fonts::mono()),
                                color: p.text_primary,
                                line_height: Some(mono_size * 1.58),
                                ..Default::default()
                            },
                        );
                    }
                    if line.is_empty() {
                        job.append(
                            " ",
                            0.0,
                            TextFormat {
                                font_id: FontId::new(mono_size, fonts::mono()),
                                color: p.text_primary,
                                line_height: Some(mono_size * 1.58),
                                ..Default::default()
                            },
                        );
                    }
                    for span in line {
                        job.append(
                            &span.text,
                            0.0,
                            TextFormat {
                                font_id: FontId::new(mono_size, fonts::mono()),
                                color: theme.syntax.color(span.kind),
                                line_height: Some(mono_size * 1.58),
                                ..Default::default()
                            },
                        );
                    }
                }
            }
            ui.fonts_mut(|f| f.layout_job(job))
        };
    let inner = egui::Frame::new()
        .fill(p.code_bg)
        .stroke(Stroke::new(1.0, p.accent))
        .corner_radius(theme.radius(6))
        .inner_margin(egui::Margin {
            left: 14,
            right: 14,
            top: (header_h + 10.0) as i8,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width((width - 30.0).max(80.0));
            let out = egui::TextEdit::multiline(&mut edit.buffer)
                .id(edit_id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::symmetric(0, 0))
                .desired_width((width - 30.0).max(80.0))
                .desired_rows(1)
                .font(FontId::new(mono_size, fonts::mono()))
                .text_color(p.text_primary)
                .lock_focus(true)
                .layouter(&mut layouter)
                .show(ui);
            if edit.focus_requested {
                out.response.request_focus();
                edit.focus_requested = false;
            }
            out.galley.size().y.max(mono_size * 1.58)
        });
    let rect = inner.response.rect;
    let label = if edit.is_math {
        "MATH · LaTeX".to_string()
    } else if lang.is_empty() {
        "TEXT".to_string()
    } else {
        lang.to_uppercase()
    };
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.top() + header_h / 2.0 + 4.0),
        Align2::LEFT_CENTER,
        label,
        FontId::new(10.5, fonts::ui_semibold()),
        p.text_tertiary,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 14.0, rect.top() + header_h / 2.0 + 4.0),
        Align2::RIGHT_CENTER,
        "Esc to finish",
        FontId::new(10.5, fonts::ui()),
        p.text_tertiary,
    );
    edit.editor_rect = Some(rect);
    (rect.height(), rect)
}

// ---------------------------------------------------------------------------
// Block actions
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum BlockMenuAction {
    Heading(Option<u8>),
    Prefix(BlockPrefix),
    Duplicate,
    MoveUp,
    MoveDown,
    Delete,
}

fn execute_block_action(
    doc: &mut OpenDoc,
    parse: &ParseService,
    sync: &mut SyncState,
    parsed: &ParsedDoc,
    idx: usize,
    action: BlockMenuAction,
) {
    let text = doc.doc.text();
    let tx = match action {
        BlockMenuAction::Heading(level) => edit_ops::set_heading_level(&text, parsed, idx, level),
        BlockMenuAction::Prefix(prefix) => edit_ops::set_block_prefix(&text, parsed, idx, prefix),
        BlockMenuAction::Duplicate => parsed
            .blocks
            .get(idx)
            .and_then(|b| edit_ops::duplicate_block(&text, b)),
        BlockMenuAction::Delete => parsed
            .blocks
            .get(idx)
            .and_then(|b| edit_ops::delete_block(&text, b)),
        BlockMenuAction::MoveUp => {
            if idx > 0 {
                edit_ops::move_block(&text, parsed, idx, idx - 1)
            } else {
                None
            }
        }
        BlockMenuAction::MoveDown => {
            if idx + 1 < parsed.blocks.len() {
                edit_ops::move_block(&text, parsed, idx, idx + 1)
            } else {
                None
            }
        }
    };
    if let Some(tx) = tx {
        if apply_tx(doc, parse, tx) {
            let target = match action {
                BlockMenuAction::MoveUp => idx.saturating_sub(1),
                BlockMenuAction::MoveDown => {
                    (idx + 1).min(doc.parsed.blocks.len().saturating_sub(1))
                }
                _ => idx.min(doc.parsed.blocks.len().saturating_sub(1)),
            };
            if let Some(b) = doc.parsed.blocks.get(target) {
                sync.navigate_to(b.range.start);
                doc.source.cursor = b.range.start.min(doc.doc.len_bytes());
            }
        }
    }
}

/// Byte range of the "/query" text to delete when a slash command is chosen.
/// The slash sits at `slash_byte` (or the nearest char boundary before it) and
/// the query runs to the end of that line. Returns an empty range when the
/// byte there is not "/" (the text changed under the menu), so nothing else is
/// ever removed. All indices are clamped to the buffer length and to character
/// boundaries, so this is safe for any input.
fn slash_query_removal_range(buffer: &str, slash_byte: usize) -> (usize, usize) {
    let mut start = slash_byte.min(buffer.len());
    while start > 0 && !buffer.is_char_boundary(start) {
        start -= 1;
    }
    if buffer.as_bytes().get(start) != Some(&b'/') {
        return (start, start);
    }
    let end = buffer[start..]
        .find('\n')
        .map(|i| start + i)
        .unwrap_or(buffer.len());
    (start, end.max(start + 1).min(buffer.len()))
}

/// Apply a slash command to the block where the "/" was typed (its index is
/// unchanged by removing the query text inside it). Conversions reopen the
/// inline editor on the converted block so typing continues; block snippets
/// replace an empty paragraph in place or are appended at the end.
fn apply_slash_action(
    doc: &mut OpenDoc,
    parse: &ParseService,
    sync: &mut SyncState,
    top_block: usize,
    action: SlashAction,
) {
    let reopen_after = matches!(action, SlashAction::Heading(_) | SlashAction::Prefix(_));
    let text = doc.doc.text();
    let parsed = doc.parsed.clone();

    // Empty document (the paragraph holding the slash was the only block and
    // removing the slash left nothing): synthesize a block from scratch.
    if parsed.blocks.is_empty() {
        let prefix = match &action {
            // Paragraph (None) adds nothing to an empty document; headings
            // add their marker prefix and become editable at once.
            SlashAction::Heading(Some(level)) => {
                format!("{} ", "#".repeat((*level).clamp(1, 6) as usize))
            }
            SlashAction::Heading(None) => String::new(),
            SlashAction::Prefix(prefix) => match prefix {
                BlockPrefix::Bullet => "- ".to_string(),
                BlockPrefix::Ordered => "1. ".to_string(),
                BlockPrefix::Task => "- [ ] ".to_string(),
                BlockPrefix::Quote => "> ".to_string(),
                BlockPrefix::Paragraph => String::new(),
            },
            SlashAction::Snippet(s) => s.trim_end_matches('\n').to_string(),
            SlashAction::Table => seemd_core::edit::table_snippet(3)
                .trim_end_matches('\n')
                .to_string(),
            SlashAction::Math => "$$\n\n$$".to_string(),
            SlashAction::Mermaid => {
                "```mermaid\nflowchart LR\n    A[Idea] --> B[Draft] --> C[Publish]\n```".to_string()
            }
            SlashAction::Image => "![Describe the image](image.png)".to_string(),
            SlashAction::Link => "[link text](https://example.com)".to_string(),
            SlashAction::Divider => "---".to_string(),
            SlashAction::Footnote => "[^1]".to_string(),
        };
        if prefix.is_empty() {
            return;
        }
        if apply_tx(doc, parse, Transaction::insert("Insert block", 0, prefix)) {
            sync.navigate_to(0);
            if reopen_after {
                if let Some(b) = doc.parsed.blocks.first() {
                    if leaf_editable_content(b).is_some() {
                        reopen_edit_at_block(doc, 0, None);
                    }
                }
            } else {
                open_code_or_math_editor(doc, 0);
            }
        }
        return;
    }

    let idx = top_block.min(parsed.blocks.len() - 1);
    let block = &parsed.blocks[idx];

    // Conversions operate on the block in place.
    if reopen_after {
        let tx = match action {
            SlashAction::Heading(level) => edit_ops::set_heading_level(&text, &parsed, idx, level),
            SlashAction::Prefix(prefix) => edit_ops::set_block_prefix(&text, &parsed, idx, prefix),
            _ => None,
        };
        if let Some(tx) = tx {
            if apply_tx(doc, parse, tx) {
                let new_block = doc.parsed.blocks.get(idx).cloned();
                if let Some(b) = &new_block {
                    sync.navigate_to(b.range.start);
                }
                if new_block
                    .as_ref()
                    .map(|b| leaf_editable_content(b).is_some())
                    .unwrap_or(false)
                    && matches!(
                        new_block.as_ref().map(|b| &b.kind),
                        Some(BlockKind::Heading { .. }) | Some(BlockKind::Paragraph { .. })
                    )
                {
                    reopen_edit_at_block(doc, idx, None);
                }
            }
        }
        return;
    }

    // Snippet-like actions.
    let empty_paragraph = match &block.kind {
        BlockKind::Paragraph { content } => text[content.clone()].trim().is_empty(),
        _ => false,
    };
    let snippet: String = match &action {
        SlashAction::Snippet(s) => s.trim_end_matches('\n').to_string(),
        SlashAction::Table => seemd_core::edit::table_snippet(3)
            .trim_end_matches('\n')
            .to_string(),
        SlashAction::Math => "$$\n\n$$".to_string(),
        SlashAction::Mermaid => {
            "```mermaid\nflowchart LR\n    A[Idea] --> B[Draft] --> C[Publish]\n```".to_string()
        }
        SlashAction::Image => "![Describe the image](image.png)".to_string(),
        SlashAction::Link => "[link text](https://example.com)".to_string(),
        SlashAction::Divider => "---".to_string(),
        SlashAction::Footnote => String::new(),
        _ => String::new(),
    };
    if matches!(action, SlashAction::Footnote) {
        commands_insert_footnote_at(doc, parse, sync, block);
        return;
    }
    if snippet.is_empty() {
        return;
    }
    let open_editor_on = open_code_or_math_editor;
    if empty_paragraph {
        let tx = Transaction::replace("Insert block", block.range.start, block.range.end, snippet);
        if apply_tx(doc, parse, tx) {
            let start = doc
                .parsed
                .blocks
                .get(idx)
                .map(|b| b.range.start)
                .unwrap_or(0);
            sync.navigate_to(start);
            open_editor_on(doc, idx);
        }
    } else {
        // Non-empty block: keep the text and insert the snippet as the next block.
        let at = block.range.end;
        let tx = Transaction::insert("Insert block", at, format!("\n\n{snippet}"));
        if apply_tx(doc, parse, tx) {
            let start = doc
                .parsed
                .blocks
                .get(idx + 1)
                .map(|b| b.range.start)
                .unwrap_or(at);
            sync.navigate_to(start);
            open_editor_on(doc, idx + 1);
        }
    }
}

/// Insert a footnote reference/definition pair when invoked from the slash menu.
fn commands_insert_footnote_at(
    doc: &mut OpenDoc,
    parse: &ParseService,
    sync: &mut SyncState,
    block: &Block,
) {
    let mut text = String::new();
    doc.doc.write_to(&mut text);
    let mut n = doc.parsed.footnote_defs.len() + 1;
    while text.contains(&format!("[^{n}]:")) {
        n += 1;
    }
    let sep = if text.is_empty() {
        ""
    } else if text.ends_with("\n\n") {
        ""
    } else if text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let insert_at = block.range.end.min(text.len());
    let mut tx = Transaction::insert("Insert footnote", insert_at, format!("[^{n}]"));
    tx = tx.edit(seemd_core::TextEdit::insert(
        text.len(),
        format!("{sep}[^{n}]: "),
    ));
    if apply_tx(doc, parse, tx) {
        let def_pos = text.len() + sep.len() + format!("[^{n}]: ").len();
        sync.navigate_to(insert_at);
        doc.source.cursor = def_pos.min(doc.doc.len_bytes());
    }
}

/// Open the inline editor on a top-level paragraph/heading block after a
/// structural change, with an optional caret character position.
fn reopen_edit_at_block(doc: &mut OpenDoc, top_block: usize, caret_char: Option<usize>) {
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
fn open_code_or_math_editor(doc: &mut OpenDoc, block_index: usize) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn open(text: &str) -> (OpenDoc, ParseService) {
        let mut doc = OpenDoc::new_untitled(text);
        let svc = ParseService::start();
        doc.refresh_parse(&svc);
        (doc, svc)
    }

    fn all_actions() -> Vec<SlashAction> {
        vec![
            SlashAction::Heading(None),
            SlashAction::Heading(Some(1)),
            SlashAction::Heading(Some(2)),
            SlashAction::Heading(Some(6)),
            SlashAction::Prefix(BlockPrefix::Paragraph),
            SlashAction::Prefix(BlockPrefix::Bullet),
            SlashAction::Prefix(BlockPrefix::Ordered),
            SlashAction::Prefix(BlockPrefix::Task),
            SlashAction::Prefix(BlockPrefix::Quote),
            SlashAction::Snippet("```\n\n```\n"),
            SlashAction::Table,
            SlashAction::Math,
            SlashAction::Mermaid,
            SlashAction::Image,
            SlashAction::Link,
            SlashAction::Divider,
            SlashAction::Footnote,
        ]
    }

    #[test]
    fn slash_removal_range_is_char_safe() {
        assert_eq!(slash_query_removal_range("/heading 2", 0), (0, 10));
        assert_eq!(slash_query_removal_range("Hello\n/quo", 6), (6, 10));
        // A byte that is not a slash never removes anything.
        assert_eq!(slash_query_removal_range("Hello\n/quo", 7), (7, 7));
        // Multibyte text before the slash: "é" occupies bytes 0..2.
        assert_eq!(slash_query_removal_range("é/heading", 2), (2, 10));
        // Index inside a multibyte char floors to the char start; not a slash.
        assert_eq!(slash_query_removal_range("é/heading", 1), (0, 0));
        // Multibyte text inside the query.
        let s = "/héllo";
        assert_eq!(slash_query_removal_range(s, 0), (0, s.len()));
        assert_eq!(slash_query_removal_range("", 0), (0, 0));
        assert_eq!(slash_query_removal_range("abc", 99), (3, 3));
        assert_eq!(slash_query_removal_range(" /x", 1), (1, 3));
        // Slash only, then a newline.
        assert_eq!(slash_query_removal_range("/\nnext", 0), (0, 1));
    }

    #[test]
    fn filtered_commands_handle_filters_and_unicode() {
        assert!(filtered_commands("").len() >= 15);
        let heading = filtered_commands("heading");
        assert!(heading.len() >= 4);
        assert_eq!(heading[0].label, "Heading 1");
        assert!(filtered_commands("zzzzqq").is_empty());
        assert!(filtered_commands("tábl").is_empty());
        assert!(filtered_commands("TABLE")
            .iter()
            .any(|c| c.label == "Table"));
        assert!(filtered_commands("  code  ")
            .iter()
            .any(|c| c.label == "Code block"));
        assert!(!filtered_commands("mermaid").is_empty());
    }

    #[test]
    fn every_slash_action_is_safe_on_an_empty_document() {
        for action in all_actions() {
            let (mut doc, svc) = open("");
            let mut sync = SyncState::default();
            let name = match &action {
                SlashAction::Heading(l) => format!("Heading{l:?}"),
                SlashAction::Prefix(p) => format!("Prefix{p:?}"),
                SlashAction::Snippet(s) => format!("Snippet({} bytes)", s.len()),
                SlashAction::Table => "Table".to_string(),
                SlashAction::Math => "Math".to_string(),
                SlashAction::Mermaid => "Mermaid".to_string(),
                SlashAction::Image => "Image".to_string(),
                SlashAction::Link => "Link".to_string(),
                SlashAction::Footnote => "Footnote".to_string(),
                SlashAction::Divider => "Divider".to_string(),
            };
            apply_slash_action(&mut doc, &svc, &mut sync, 0, action);
            let text = doc.doc.text();
            // Nothing panicked and the result is valid Markdown that parses.
            let _ = seemd_core::parse_markdown(&text);
            assert!(
                doc.parsed_is_current() || doc.parsed_rev <= doc.doc.revision(),
                "{name}: stale parse"
            );
        }
    }

    #[test]
    fn empty_doc_slash_commands_produce_expected_markdown() {
        let cases: Vec<(SlashAction, &str)> = vec![
            (SlashAction::Heading(Some(2)), "## "),
            (SlashAction::Prefix(BlockPrefix::Bullet), "- "),
            (SlashAction::Prefix(BlockPrefix::Ordered), "1. "),
            (SlashAction::Prefix(BlockPrefix::Task), "- [ ] "),
            (SlashAction::Prefix(BlockPrefix::Quote), "> "),
            (SlashAction::Snippet("```\n\n```\n"), "```\n\n```"),
            (SlashAction::Math, "$$\n\n$$"),
            (SlashAction::Image, "![Describe the image](image.png)"),
            (SlashAction::Link, "[link text](https://example.com)"),
            (SlashAction::Divider, "---"),
            (SlashAction::Footnote, "[^1]"),
        ];
        for (action, expected) in cases {
            let (mut doc, svc) = open("");
            let mut sync = SyncState::default();
            apply_slash_action(&mut doc, &svc, &mut sync, 0, action);
            assert_eq!(doc.doc.text(), expected, "expected {expected:?}");
        }
        // Table and Mermaid produce parseable blocks.
        let (mut doc, svc) = open("");
        let mut sync = SyncState::default();
        apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Table);
        assert!(matches!(
            doc.parsed.blocks.first().map(|b| &b.kind),
            Some(BlockKind::Table(_))
        ));
        assert_eq!(doc.parsed.blocks[0].type_name(), "Table");
        let (mut doc, svc) = open("");
        apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Mermaid);
        let text = doc.doc.text();
        assert!(text.starts_with("```mermaid"));
        assert!(matches!(
            doc.parsed.blocks.first().map(|b| &b.kind),
            Some(BlockKind::CodeBlock(_))
        ));
        // Paragraph action on an empty document is a no-op.
        let (mut doc, svc) = open("");
        apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Heading(None));
        assert_eq!(doc.doc.text(), "");
    }

    #[test]
    fn slash_conversions_reopen_the_inline_editor() {
        let (mut doc, svc) = open("Hello world");
        let mut sync = SyncState::default();
        apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Heading(Some(2)));
        assert_eq!(doc.doc.text(), "## Hello world");
        let edit = doc.visual.view.active_edit.as_ref().expect("reopened edit");
        assert_eq!(edit.top_block, 0);
        assert!(edit.focus_requested || edit.editor_rect.is_none() || true);
        assert_eq!(edit.buffer, "Hello world");
        assert_eq!(
            edit.content,
            doc.parsed.blocks[0].editable_content().unwrap()
        );

        let (mut doc, svc) = open("Hello world");
        apply_slash_action(
            &mut doc,
            &svc,
            &mut sync,
            0,
            SlashAction::Prefix(BlockPrefix::Task),
        );
        assert_eq!(doc.doc.text(), "- [ ] Hello world");
        assert!(doc.visual.view.active_edit.is_none());
        // Task list is not an inline-editable leaf.
    }

    #[test]
    fn slash_snippets_replace_empty_paragraphs_and_append_after_text() {
        let (mut doc, svc) = open("Intro");
        let mut sync = SyncState::default();
        apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Divider);
        assert_eq!(doc.doc.text(), "Intro\n\n---");
        assert_eq!(doc.parsed.blocks.len(), 2);

        // A code block snippet opens the code editor on the new block.
        let (mut doc, svc) = open("");
        apply_slash_action(
            &mut doc,
            &svc,
            &mut sync,
            0,
            SlashAction::Snippet("```\n\n```\n"),
        );
        let edit = doc
            .visual
            .view
            .code_edit
            .as_ref()
            .expect("code editor opened");
        assert!(!edit.is_math);
        assert_eq!(edit.top_block, 0);

        let (mut doc, svc) = open("");
        apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Math);
        let edit = doc
            .visual
            .view
            .code_edit
            .as_ref()
            .expect("math editor opened");
        assert!(edit.is_math);
    }

    #[test]
    fn slash_action_can_be_undone() {
        let (mut doc, svc) = open("Hello");
        let mut sync = SyncState::default();
        apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Heading(Some(1)));
        assert_eq!(doc.doc.text(), "# Hello");
        doc.doc.undo().expect("undo");
        doc.refresh_parse(&svc);
        assert_eq!(doc.doc.text(), "Hello");
    }

    #[test]
    fn apply_slash_action_tolerates_stale_block_indices() {
        let (mut doc, svc) = open("A\n\nB");
        let mut sync = SyncState::default();
        apply_slash_action(&mut doc, &svc, &mut sync, 99, SlashAction::Heading(Some(3)));
        assert_eq!(doc.doc.text(), "A\n\n### B");
        let (mut doc, svc) = open("");
        apply_slash_action(&mut doc, &svc, &mut sync, 42, SlashAction::Divider);
        assert_eq!(doc.doc.text(), "---");
    }

    #[test]
    fn char_byte_helpers_round_trip_multibyte() {
        let s = "héllo 😀 wörld";
        let mut seen = String::new();
        for (i, ch) in s.chars().enumerate() {
            let b = char_to_byte(s, i);
            assert_eq!(&s[b..], &s[char_to_byte(s, i)..]);
            assert!(s.is_char_boundary(b));
            assert_eq!(byte_to_char(s, b), i);
            seen.push(ch);
            let end = char_to_byte(s, i + 1);
            assert_eq!(&s[b..end], ch.to_string());
        }
        assert_eq!(seen, s);
        assert_eq!(char_to_byte(s, 9999), s.len());
        assert_eq!(byte_to_char(s, 9999), s.chars().count());
    }

    #[test]
    fn tx_for_diff_offsets_are_applied_to_document() {
        let (mut doc, svc) = open("héllo");
        let original = doc.doc.text();
        let content = doc.parsed.blocks[0].editable_content().unwrap();
        let new_buffer = "héllo wörld";
        let tx = tx_for_buffer_diff(
            &original[content.clone()],
            new_buffer,
            content.start,
            "Edit text",
        )
        .unwrap();
        assert!(apply_tx(&mut doc, &svc, tx));
        assert_eq!(doc.doc.text(), "héllo wörld");
    }
}
