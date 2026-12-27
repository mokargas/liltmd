use eframe::egui::Pos2;
use liltmd_core::edit as edit_ops;
use liltmd_core::markdown::{Block, BlockKind};
use liltmd_core::{BlockPrefix, Transaction};

use crate::doc::{OpenDoc, ParseService};
use crate::sync::SyncState;

use super::edit_state::{
    apply_tx, char_to_byte, leaf_editable_content, open_code_or_math_editor, reopen_edit_at_block,
    CodeEdit, InlineEdit, SlashState,
};

// ---------------------------------------------------------------------------
// Slash commands
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub(super) enum SlashAction {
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

pub(super) struct SlashCommand {
    pub(super) icon: &'static str,
    pub(super) label: &'static str,
    pub(super) hint: &'static str,
    keywords: &'static str,
    pub(super) action: SlashAction,
}

pub(super) fn slash_commands() -> Vec<SlashCommand> {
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

pub(super) fn filtered_commands(query: &str) -> Vec<SlashCommand> {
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

/// Byte range of the "/query" text to delete when a slash command is chosen.
/// The slash sits at `slash_byte` (or the nearest char boundary before it) and
/// the query runs to the end of that line. Returns an empty range when the
/// byte there is not "/" (the text changed under the menu), so nothing else is
/// ever removed. All indices are clamped to the buffer length and to character
/// boundaries, so this is safe for any input.
pub(super) fn slash_query_removal_range(buffer: &str, slash_byte: usize) -> (usize, usize) {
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
pub(super) fn apply_slash_action(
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
            SlashAction::Table => liltmd_core::edit::table_snippet(3)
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
        SlashAction::Table => liltmd_core::edit::table_snippet(3)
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
pub(super) fn commands_insert_footnote_at(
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
    tx = tx.edit(liltmd_core::TextEdit::insert(
        text.len(),
        format!("{sep}[^{n}]: "),
    ));
    if apply_tx(doc, parse, tx) {
        let def_pos = text.len() + sep.len() + format!("[^{n}]: ").len();
        sync.navigate_to(insert_at);
        doc.source.cursor = def_pos.min(doc.doc.len_bytes());
    }
}

/// Keep the slash query in sync with the text between the "/" and the caret.
/// Byte indices are clamped to character boundaries.
pub(super) fn sync_slash_state(
    edit: &mut InlineEdit,
    slash_slot: &mut Option<SlashState>,
    left_margin: f32,
    top_pad: f32,
) {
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
                if full_q.chars().count() > 40 || edit.buffer[start..caret_byte].contains('\n') {
                    *slash_slot = None;
                } else {
                    let _ = q;
                    slash.query = full_q.to_string();
                }
            } else {
                *slash_slot = None;
            }
        } else {
            *slash_slot = None;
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
                *slash_slot = Some(SlashState {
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
}

/// Execute a chosen slash command: remove the "/query" from the active edit,
/// apply the action, and carry any reopened editor back into the frame slots.
pub(super) fn execute_pending_action(
    doc: &mut OpenDoc,
    parse_service: &ParseService,
    sync: &mut SyncState,
    action: SlashAction,
    top_block: usize,
    slash_byte: usize,
    active_edit_slot: &mut Option<InlineEdit>,
    code_edit_slot: &mut Option<CodeEdit>,
    slash_slot: &mut Option<SlashState>,
) {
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
    // A conversion may have reopened the inline editor on the converted block
    // (stored on the document's view state while the local `view` is taken);
    // carry it back into this frame's slot.
    if let Some(reopened) = doc.visual.view.active_edit.take() {
        *active_edit_slot = Some(reopened);
        *slash_slot = None;
    }
    if let Some(opened) = doc.visual.view.code_edit.take() {
        *code_edit_slot = Some(opened);
    }
}
