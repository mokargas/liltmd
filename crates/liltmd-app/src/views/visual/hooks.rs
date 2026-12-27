use liltmd_core::markdown::BlockKind;

use super::edit_state::{byte_to_char, char_to_byte, InlineEdit};

/// Top-level block currently being edited in the visual view, if any.
pub fn current_block(app: &crate::app::LiltMdApp) -> Option<usize> {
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
pub fn cancel_edit(app: &mut crate::app::LiltMdApp) {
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
pub fn format_inline_selection(app: &mut crate::app::LiltMdApp, marker: &str) -> bool {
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
        liltmd_core::inline::toggle_inline_marker(&edit.buffer, &(byte_lo..byte_hi), marker)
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
pub fn format_link_selection(app: &mut crate::app::LiltMdApp) -> bool {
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
pub fn start_demo_edit(app: &mut crate::app::LiltMdApp) {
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
