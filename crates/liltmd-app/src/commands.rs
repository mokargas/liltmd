//! Editing commands invoked from menus, the toolbar, keyboard shortcuts and
//! contextual controls. They operate on the active document through targeted
//! transactions so every view and the undo stack stay in sync.

use std::path::Path;

use eframe::egui;

use liltmd_core::edit::{self, insert_image, insert_link, set_block_prefix, set_heading_level};
use liltmd_core::{BlockKind, BlockPrefix, ParsedDoc, Transaction};

use crate::app::LiltMdApp;
use crate::views;
use crate::workspace::Pane;

/// Top-level block index containing the current insertion point: the active
/// visual editor block when editing visually, otherwise the source cursor.
pub fn active_block_index(app: &LiltMdApp) -> Option<usize> {
    let doc = app.active_doc()?;
    if !app.can_edit() {
        return None;
    }
    if app.active_view == Some(Pane::Visual) {
        if let Some(idx) = views::visual::current_block(app) {
            return Some(idx);
        }
    }
    let parsed = &doc.parsed;
    if parsed.blocks.is_empty() {
        return None;
    }
    let byte = doc.source.cursor.min(doc.doc.len_bytes());
    if let Some(i) = parsed.top_level_index_at(byte) {
        return Some(i);
    }
    let next = parsed.blocks.partition_point(|b| b.range.start < byte);
    Some(next.min(parsed.blocks.len() - 1))
}

/// Human label of the block at the cursor (shown on the toolbar heading menu).
pub fn current_block_label(doc: &crate::doc::OpenDoc) -> String {
    let parsed = &doc.parsed;
    if parsed.blocks.is_empty() {
        return "Paragraph".into();
    }
    let byte = doc.source.cursor.min(doc.doc.len_bytes());
    if let Some(b) = parsed.block_at(byte) {
        return b.type_name().to_string();
    }
    let next = parsed.blocks.partition_point(|b| b.range.start < byte);
    parsed
        .blocks
        .get(next.min(parsed.blocks.len() - 1))
        .map(|b| b.type_name().to_string())
        .unwrap_or_else(|| "Paragraph".into())
}

/// Convert the current block to a heading of `level`, or to a paragraph when
/// `level` is `None`.
pub fn set_active_heading(app: &mut LiltMdApp, level: Option<u8>) {
    let Some(idx) = active_block_index(app) else {
        return;
    };
    let Some(doc) = app.active_doc() else { return };
    let mut text = String::new();
    doc.doc.write_to(&mut text);
    let Some(tx) = set_heading_level(&text, &doc.parsed, idx, level) else {
        app.toast(
            crate::app::ToastKind::Info,
            "This block cannot become a heading",
        );
        return;
    };
    views::visual::cancel_edit(app);
    if app.apply_tx(tx) {
        let doc = &mut app.docs[app.active];
        doc.source.cursor = doc
            .parsed
            .blocks
            .get(idx)
            .map(|b| b.range.start)
            .unwrap_or(doc.source.cursor)
            .min(doc.doc.len_bytes());
    }
}

/// Convert the current block into a list/quote/paragraph.
pub fn toggle_block_prefix(app: &mut LiltMdApp, prefix: BlockPrefix) {
    let Some(idx) = active_block_index(app) else {
        return;
    };
    let Some(doc) = app.active_doc() else { return };
    let mut text = String::new();
    doc.doc.write_to(&mut text);
    let Some(tx) = set_block_prefix(&text, &doc.parsed, idx, prefix) else {
        app.toast(
            crate::app::ToastKind::Info,
            "This block cannot be converted that way",
        );
        return;
    };
    views::visual::cancel_edit(app);
    if app.apply_tx(tx) {
        let doc = &mut app.docs[app.active];
        doc.source.cursor = doc
            .parsed
            .blocks
            .get(idx)
            .map(|b| b.range.start)
            .unwrap_or(doc.source.cursor)
            .min(doc.doc.len_bytes());
    }
}

/// Toggle an inline marker (`**`, `*`, `~~`, `` ` ``) around the current
/// selection, either in the visual inline editor or in the source editor.
pub fn format_inline(app: &mut LiltMdApp, marker: &str) {
    if !app.can_edit()
        || (app.active_view == Some(Pane::Visual)
            && views::visual::format_inline_selection(app, marker))
    {
        return;
    }
    let Some(doc) = app.active_doc() else { return };
    let mut text = String::new();
    doc.doc.write_to(&mut text);
    let (start, end) = doc
        .source
        .selection
        .map(|(s, e)| (s.min(e).min(text.len()), s.max(e).min(text.len())))
        .unwrap_or_else(|| {
            let c = doc.source.cursor.min(text.len());
            (c, c)
        });
    let start = liltmd_core::text::floor_char_boundary(&text, start);
    let end = liltmd_core::text::floor_char_boundary(&text, end);
    let Some(tx) = edit::toggle_inline(&text, &(start..end), marker) else {
        return;
    };
    // Where should the caret land? For wrapping a selection, keep it selected
    // inside the markers; for an empty selection, place it between the pair.
    let delta_start = marker.len();
    if app.apply_tx(tx) {
        let doc = &mut app.docs[app.active];
        let new_start = if start == end {
            start + delta_start
        } else {
            start + delta_start + (end - start)
        };
        doc.source.cursor = new_start.min(doc.doc.len_bytes());
        doc.source.selection = None;
    }
}

/// Wrap the current selection in a Markdown link using the clipboard as the
/// default URL when it looks like one.
pub fn format_link(app: &mut LiltMdApp) {
    if !app.can_edit()
        || (app.active_view == Some(Pane::Visual) && views::visual::format_link_selection(app))
    {
        return;
    }
    let Some(doc) = app.active_doc() else { return };
    let mut text = String::new();
    doc.doc.write_to(&mut text);
    let (start, end) = doc
        .source
        .selection
        .map(|(s, e)| (s.min(e).min(text.len()), s.max(e).min(text.len())))
        .unwrap_or_else(|| {
            let c = doc.source.cursor.min(text.len());
            (c, c)
        });
    let start = liltmd_core::text::floor_char_boundary(&text, start);
    let end = liltmd_core::text::floor_char_boundary(&text, end);
    let hint = ui_clipboard_hint();
    let url = hint.unwrap_or_else(|| "https://".to_string());
    let label = if start == end {
        "link".to_string()
    } else {
        text[start..end].to_string()
    };
    let tx = Transaction::replace("Insert link", start, end, format!("[{label}]({url})"));
    if app.apply_tx(tx) {
        let doc = &mut app.docs[app.active];
        // Put the caret inside the URL so the user can adjust it.
        let url_start = start + 1 + label.len() + 2;
        doc.source.cursor = (url_start + url.len()).min(doc.doc.len_bytes());
        doc.source.selection = None;
    }
}

fn ui_clipboard_hint() -> Option<String> {
    None
}

/// Insert `snippet` as a new block at the end of the document and place the
/// caret inside it.
pub fn insert_snippet(app: &mut LiltMdApp, snippet: &str) -> usize {
    let Some(doc) = app.active_doc() else {
        return 0;
    };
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
    let tx = Transaction::insert("Insert block", at, insert);
    views::visual::cancel_edit(app);
    if app.apply_tx(tx) {
        let doc = &mut app.docs[app.active];
        doc.source.cursor = block_start.min(doc.doc.len_bytes());
        doc.source.selection = None;
        app.sync.navigate_to(block_start);
    }
    block_start
}

/// Open a native file picker and insert the chosen image as Markdown.
pub fn insert_image_dialog(app: &mut LiltMdApp) {
    let mut dialog = rfd::FileDialog::new()
        .add_filter(
            "Images",
            &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp"],
        )
        .add_filter("All files", &["*"]);
    if let Some(dir) = &app.cfg.last_dir {
        dialog = dialog.set_directory(dir);
    }
    let Some(path) = dialog.pick_file() else {
        return;
    };
    let doc_dir = app
        .active_doc()
        .and_then(|d| d.doc.path.as_ref())
        .and_then(|p| p.parent())
        .map(|p| p.to_path_buf());
    let display_path = match (
        &doc_dir,
        path.strip_prefix(doc_dir.as_ref().unwrap_or(&path)),
    ) {
        (Some(_), Ok(rel)) if !rel.as_os_str().is_empty() => {
            rel.to_string_lossy().replace('\\', "/")
        }
        _ => path.to_string_lossy().replace('\\', "/"),
    };
    let alt = path
        .file_stem()
        .map(|s| s.to_string_lossy().replace(['-', '_'], " "))
        .unwrap_or_else(|| "image".into());
    let Some(doc) = app.active_doc() else { return };
    let mut text = String::new();
    doc.doc.write_to(&mut text);
    let cursor = doc.source.cursor.min(text.len());
    let range = doc
        .source
        .selection
        .map(|(a, b)| a.min(b)..a.max(b))
        .unwrap_or(cursor..cursor);
    if let Some(tx) = insert_image(&text, &range, &display_path, &alt) {
        if app.apply_tx(tx) {
            let doc = &mut app.docs[app.active];
            doc.source.cursor =
                (range.start + format!("![{alt}]({display_path})").len()).min(doc.doc.len_bytes());
            doc.source.selection = None;
        }
    }
}

/// Insert a footnote reference at the caret and its definition at the end.
pub fn insert_footnote(app: &mut LiltMdApp) {
    let Some(doc) = app.active_doc() else { return };
    let mut text = String::new();
    doc.doc.write_to(&mut text);
    let mut n = doc.parsed.footnote_defs.len() + 1;
    while text.contains(&format!("[^{n}]:")) {
        n += 1;
    }
    let cursor = doc.source.cursor.min(text.len());
    let mut tx = Transaction::insert("Insert footnote", cursor, format!("[^{n}]"));
    let sep = if text.is_empty() {
        ""
    } else if text.ends_with("\n\n") {
        ""
    } else if text.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let def_start = text.len() + sep.len() + format!("[^{n}]").len() + 3;
    tx = tx.edit(liltmd_core::TextEdit::insert(
        text.len(),
        format!("{sep}[^{n}]: "),
    ));
    views::visual::cancel_edit(app);
    if app.apply_tx(tx) {
        let doc = &mut app.docs[app.active];
        doc.source.cursor = def_start.min(doc.doc.len_bytes());
        doc.source.selection = None;
        app.sync.navigate_to(text.len());
    }
}

/// Replace the whole active document with `content` (used by demo and test
/// modes; goes through a normal transaction so undo works).
pub fn set_document_content(app: &mut LiltMdApp, content: &str) {
    let Some(doc) = app.active_doc() else { return };
    let len = doc.doc.len_bytes();
    let tx = Transaction::replace("Replace document", 0, len, content);
    // Demo setup loads the fixture even when the selected preset is Reading.
    app.apply_transaction(tx);
    if let Some(doc) = app.active_doc_mut() {
        doc.source.cursor = 0;
        doc.source.selection = None;
        doc.source.scroll_to_byte = Some(0);
    }
    app.sync.navigate_to(0);
}

/// Configure UI state and content for screenshot / QA demos.
pub fn setup_demo(app: &mut LiltMdApp, demo: &str, ctx: &egui::Context) {
    // Screenshot runs should not persist their temporary preferences.
    app.cfg.restore_session = false;
    if demo == "welcome" {
        return;
    }
    if app.docs.is_empty() {
        app.new_document();
    }
    if let Some(doc) = app.active_doc_mut() {
        doc.visual.view.pending_demo = Some(demo.to_string());
    }
    match demo {
        "default" => {
            set_document_content(app, DEMO_DOC);
        }
        "empty" => {
            set_document_content(app, "");
            if let Some(doc) = app.active_doc() {
                let _ = doc;
            }
            crate::commands::focus_visual_editor(app);
        }
        "table" => {
            set_document_content(app, DEMO_TABLE_DOC);
            let _ = ctx;
        }
        "table_edit" => {
            set_document_content(app, DEMO_TABLE_DOC);
            if let Some(doc) = app.active_doc_mut() {
                if let Some((idx, table)) =
                    doc.parsed
                        .blocks
                        .iter()
                        .enumerate()
                        .find_map(|(i, b)| match &b.kind {
                            BlockKind::Table(t) => Some((i, t)),
                            _ => None,
                        })
                {
                    if let Some(cell) = table.rows.first().and_then(|r| r.cells.get(1)) {
                        doc.visual.view.table.top_block = idx;
                        doc.visual.view.table.active_cell = Some((Some(0), 1));
                        doc.visual.view.table.buffer =
                            doc.doc.slice(cell.content.start, cell.content.end);
                        doc.visual.view.table.original = doc.visual.view.table.buffer.clone();
                        doc.visual.view.table.focus_requested = true;
                    }
                }
            }
        }
        "typing" => {
            set_document_content(app, TYPING_DOC);
            if let Some(doc) = app.active_doc_mut() {
                if let Some((i, block)) = doc
                    .parsed
                    .blocks
                    .iter()
                    .enumerate()
                    .find(|(_, b)| matches!(b.kind, BlockKind::Paragraph { .. }))
                {
                    if let BlockKind::Paragraph { content } = &block.kind {
                        let text = doc.doc.text();
                        doc.visual.view.active_edit = Some(crate::views::visual::InlineEdit {
                            top_block: i,
                            block: block.clone(),
                            content: content.clone(),
                            buffer: text[content.clone()].to_string(),
                            original: text[content.clone()].to_string(),
                            base_rev: doc.doc.revision(),
                            focus_requested: true,
                            select_all: true,
                            pending_cursor: None,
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
        "focus" => {
            set_document_content(app, DEMO_DOC);
            app.focus_mode = true;
        }
        "select" => {
            set_document_content(app, DEMO_DOC);
            if let Some(doc) = app.active_doc_mut() {
                if let Some((i, block)) = doc
                    .parsed
                    .blocks
                    .iter()
                    .enumerate()
                    .find(|(_, b)| matches!(b.kind, BlockKind::Paragraph { .. }))
                {
                    if let BlockKind::Paragraph { content } = &block.kind {
                        let text = doc.doc.text();
                        doc.visual.view.active_edit = Some(crate::views::visual::InlineEdit {
                            top_block: i,
                            block: block.clone(),
                            content: content.clone(),
                            buffer: text[content.clone()].to_string(),
                            original: text[content.clone()].to_string(),
                            base_rev: doc.doc.revision(),
                            focus_requested: true,
                            select_all: true,
                            pending_cursor: None,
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
        "math" => {
            set_document_content(app, DEMO_MATH_DOC);
        }
        "search" => {
            set_document_content(app, DEMO_DOC);
            app.open_find(true);
            app.search.query = "markdown".into();
            app.search.replacement = "Markdown".into();
            app.search.dirty = true;
            app.search.focus_requested = true;
            app.refresh_search();
        }
        "settings" => {
            set_document_content(app, DEMO_DOC);
            app.settings_open = true;
        }
        "quit" => {
            set_document_content(app, DEMO_DOC);
            app.modal = Some(crate::app::Modal::ConfirmQuit);
        }
        "geist" => {
            set_document_content(app, DEMO_DOC);
            app.cfg.typography.doc_font = crate::theme::DocFont::Geist;
        }
        "mono" => {
            set_document_content(app, DEMO_DOC);
            app.cfg.typography.doc_font = crate::theme::DocFont::Mono;
            app.cfg.typography.doc_font_size = 15.5;
        }
        "newdoc" => {
            set_document_content(app, DEMO_DOC);
            app.new_document();
        }
        "shortcuts" => {
            set_document_content(app, DEMO_DOC);
            app.shortcuts_open = true;
        }
        "updates" => {
            set_document_content(app, DEMO_DOC);
            let mut version = semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
            version.patch += 1;
            app.cfg.updates.available = Some(crate::updates::Release {
                version,
                notes: "- Find and Replace now use a single focus border.\n- Open the GitHub repository from About LiltMD.".into(),
            });
            app.update_open = true;
        }
        "about" => {
            set_document_content(app, DEMO_DOC);
            app.about_open = true;
        }
        "slash" => {
            set_document_content(app, DEMO_DOC);
        }
        "long" => {
            let mut text = String::new();
            for i in 1..=60 {
                text.push_str(&format!("## Section {i}\n\nParagraph {i} with **bold**, *italic* and `code`. Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.\n\n"));
                if i % 5 == 0 {
                    text.push_str("- item one\n- item two\n- item three\n\n");
                }
            }
            set_document_content(app, &text);
        }
        _ => {
            set_document_content(app, DEMO_DOC);
        }
    }
}

/// Focus the visual editor's first paragraph for typing demos.
pub fn focus_visual_editor(app: &mut LiltMdApp) {
    views::visual::start_demo_edit(app);
}

pub fn markdown_toggle_inline(
    text: &str,
    range: &std::ops::Range<usize>,
    marker: &str,
) -> Option<Transaction> {
    edit::toggle_inline(text, range, marker)
}

pub fn link_transaction(
    text: &str,
    range: &std::ops::Range<usize>,
    url: &str,
    title: Option<&str>,
) -> Option<Transaction> {
    insert_link(text, range, url, title)
}

pub fn parsed_blocks_count(parsed: &ParsedDoc) -> usize {
    parsed.blocks.len()
}

pub fn block_kind_is_heading(parsed: &ParsedDoc, idx: usize) -> bool {
    matches!(
        parsed.blocks.get(idx).map(|b| &b.kind),
        Some(BlockKind::Heading { .. })
    )
}

pub fn image_path_for_doc(doc_path: Option<&Path>, pick: &Path) -> String {
    if let (Some(dir), Some(parent)) = (doc_path.and_then(|p| p.parent()), pick.parent()) {
        if let Ok(rel) = pick.strip_prefix(dir) {
            let _ = parent;
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    pick.to_string_lossy().replace('\\', "/")
}

pub const DEMO_DOC: &str = r#"---
title: LiltMD Field Notes
author: Ada Winters
date: 2026-12-25
---

# A calmer place to write

LiltMD keeps the Markdown **exactly as you typed it** while letting you edit it
visually. Each edit changes only the text you touch. You can undo it at any time.

## Why another editor?

Most editors ask you to choose between *raw source* and a black-box rich-text
view. LiltMD gives you both, plus a rendered preview, all pointing at the same
buffer and sharing one undo history.

> Good tools disappear. The document should feel like paper, not a form.

### What is inside

- **Three synchronized views**: source, visual and preview
- **Source-preserving edits** with shared undo and redo
- Task lists that actually work:
  - [x] Dockable workspace panes
  - [x] Live preview under 16 ms
  - [ ] Ship the 1.0 release

1. Open a file or drag one onto the window
2. Write in the view that suits the moment
3. Save your work. LiltMD uses atomic saves and keeps crash recovery snapshots.

## A table of small things

| Feature | Shortcut | Notes |
| :--- | :---: | ---: |
| Bold | `Ctrl+B` | wraps the selection |
| Find | `Ctrl+F` | literal, whole-word or regex |
| Focus mode | `F11` | hides all chrome |

## Code and formulas

```rust
fn greet(name: &str) -> String {
    // A tiny function, highlighted natively.
    format!("Hello, {name}!")
}
```

Inline math such as $e^{i\pi} + 1 = 0$ sits comfortably in a sentence, and
display math gets its own stage:

$$
\sum_{k=1}^{n} k = \frac{n(n+1)}{2}
$$

## A diagram

```mermaid
flowchart LR
    A[Draft] --> B{Reads well?}
    B -->|yes| C[Publish]
    B -->|no| A
```

---

Footnotes work too.[^note]

[^note]: This is a footnote definition, kept exactly where you wrote it.
"#;

pub const TYPING_DOC: &str = "Hello world.\n\nA second paragraph stays untouched.\n";

pub const DEMO_TABLE_DOC: &str = r#"# Quarterly plan

Click any cell to edit it directly. Use the table toolbar to add or remove
rows and columns, or to change alignment.

| Area | Owner | Status | Progress |
| :--- | :--- | :---: | ---: |
| Document engine | Ada | Done | 100% |
| Visual editor | Grace | In progress | 72% |
| Preview | Linus | In progress | 64% |
| Packaging | Margaret | Planned | 5% |

A second table exercises alignment defaults:

Name | Role | Notes
--- | --- | ---
LiltMD | Editor | Native Rust
wgpu | Renderer | GPU accelerated
"#;

pub const DEMO_MATH_DOC: &str = r#"# Mathematics

Inline expressions like $a^2 + b^2 = c^2$ flow with the text.

## Quadratic formula

$$
x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
$$

## Sums and integrals

$$
\sum_{i=1}^{n} i^2 = \frac{n(n+1)(2n+1)}{6}
$$

## A matrix

$$
\begin{pmatrix}
a & b \\
c & d
\end{pmatrix}
\begin{pmatrix} x \\ y \end{pmatrix}
=
\begin{pmatrix} ax + by \\ cx + dy \end{pmatrix}
$$

## Cases

$$
|x| = \begin{cases} x & \text{if } x \ge 0 \\ -x & \text{if } x < 0 \end{cases}
$$
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshot_demos_include_the_blocks_they_showcase() {
        let parsed = liltmd_core::parse_markdown(DEMO_DOC);
        assert!(parsed.frontmatter.is_some());
        assert!(!parsed.outline.is_empty());
        assert!(parsed
            .blocks
            .iter()
            .any(|b| matches!(b.kind, BlockKind::Table(_))));
        let table_doc = liltmd_core::parse_markdown(DEMO_TABLE_DOC);
        assert_eq!(
            table_doc
                .blocks
                .iter()
                .filter(|b| matches!(b.kind, BlockKind::Table(_)))
                .count(),
            2
        );
        let math_doc = liltmd_core::parse_markdown(DEMO_MATH_DOC);
        assert!(math_doc
            .blocks
            .iter()
            .any(|b| matches!(b.kind, BlockKind::MathBlock { .. })));
    }

    #[test]
    fn image_path_relativizes_sibling_files() {
        let doc = Path::new("C:/notes/essay.md");
        let pick = Path::new("C:/notes/images/fig one.png");
        assert_eq!(image_path_for_doc(Some(doc), pick), "images/fig one.png");
        assert_eq!(
            image_path_for_doc(None, pick),
            "C:/notes/images/fig one.png"
        );
    }
}
