//! Direct cell editing and structural operations for Markdown tables in the
//! Visual view: click a cell to edit it, Tab/Enter to move, and a contextual
//! toolbar for rows, columns and alignment.

use eframe::egui::{
    self, Align, Align2, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use liltmd_core::edit as edit_ops;
use liltmd_core::markdown::{Alignment, Block, TableBlock, TableRow};
use liltmd_core::Transaction;

use crate::rich::table::{self, TableFlavor, PAD_X};
use crate::theme::{Theme, TypographySettings};
use crate::widgets;

/// Persistent state for the table being edited in a document.
#[derive(Default)]
pub struct TableUiState {
    pub top_block: usize,
    pub active_cell: Option<(Option<usize>, usize)>,
    pub buffer: String,
    pub original: String,
    pub base_rev: u64,
    pub focus_requested: bool,
    pub restore_selection: Option<(usize, usize)>,
    pub hovered: bool,
    /// Set when the active cell should be cleared after the frame.
    pub clear_cell: bool,
    /// Pending move to another cell after an edit commit.
    pub move_to: Option<(Option<usize>, usize)>,
    /// Keep the table live even when no cell is focused (e.g. while its
    /// toolbar is being used).
    pub keep_alive: bool,
}

impl TableUiState {
    pub fn begin_block(&mut self, top_block: usize) {
        if self.top_block != top_block {
            *self = TableUiState {
                top_block,
                ..Default::default()
            };
        }
    }

    pub fn active(&self) -> bool {
        self.active_cell.is_some()
    }
}

pub struct TableOutput {
    pub selection: Option<std::ops::Range<usize>>,
    pub height: f32,
    pub rect: Rect,
    pub edits: Vec<Transaction>,
}

fn row_cells(table: &TableBlock, row: Option<usize>) -> Option<&TableRow> {
    match row {
        None => Some(&table.header),
        Some(i) => table.rows.get(i),
    }
}

fn cell_text_x(cell_rect: Rect, text_w: f32, pad_x: f32, align: Alignment) -> f32 {
    match align {
        Alignment::Center => cell_rect.center().x - text_w / 2.0,
        Alignment::Right => cell_rect.right() - pad_x - text_w,
        Alignment::Left | Alignment::None => cell_rect.left() + pad_x,
    }
}

fn cell_align2(align: Alignment) -> Align2 {
    match align {
        Alignment::Center => Align2::CENTER_CENTER,
        Alignment::Right => Align2::RIGHT_CENTER,
        Alignment::Left | Alignment::None => Align2::LEFT_CENTER,
    }
}

/// Render an editable table block. `block` is the top-level table block and
/// `table` its parsed structure. `text` is the full document text.
pub fn show_table(
    ui: &mut Ui,
    theme: &Theme,
    typo: &TypographySettings,
    text: &str,
    block: &Block,
    table: &TableBlock,
    state: &mut TableUiState,
    width: f32,
    mirror: Option<std::ops::Range<usize>>,
) -> TableOutput {
    let p = &theme.palette;
    let pad_x = PAD_X;

    // Validate active cell against the current table structure.
    if let Some((row, col)) = state.active_cell {
        let valid = row_cells(table, row)
            .and_then(|r| r.cells.get(col))
            .is_some();
        if !valid {
            state.active_cell = None;
        }
    }
    if state.base_rev != 0 && state.active_cell.is_none() {
        state.buffer.clear();
    }

    let (header_base, body_base) = table::table_bases(theme, typo);
    let geometry = table::table_geometry(ui, text, table, width, theme, typo, TableFlavor::Visual);
    let cols = geometry.cols;
    let col_w = &geometry.col_w;
    let table_w: f32 = col_w.iter().sum();

    let mut edits: Vec<Transaction> = Vec::new();
    let start = ui.cursor().min;

    // Contextual table toolbar (shown while a cell is active).
    if let Some((row, col)) = state.active_cell {
        let (toolbar_rect, _) = ui.allocate_exact_size(Vec2::new(table_w, 30.0), Sense::hover());
        let painter = ui.painter().with_clip_rect(ui.clip_rect());
        painter.rect_filled(toolbar_rect, theme.radius(6), p.bg_subtle);
        painter.rect_stroke(
            toolbar_rect.shrink(0.5),
            theme.radius(6),
            Stroke::new(1.0, p.border_subtle),
            StrokeKind::Inside,
        );
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(toolbar_rect.shrink2(Vec2::new(4.0, 2.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 1.0;
        child.label(
            egui::RichText::new(egui_phosphor::regular::TABLE)
                .font(widgets::phosphor(13.0))
                .color(p.text_tertiary),
        );
        child.add_space(2.0);
        if widgets::icon_button_sized(
            &mut child,
            theme,
            egui_phosphor::regular::ROWS_PLUS_TOP,
            "Insert row above",
            false,
            26.0,
            14.0,
        )
        .clicked()
        {
            if let Some(tx) = edit_ops::table_insert_row(text, table, row, false) {
                edits.push(tx);
            }
        }
        if widgets::icon_button_sized(
            &mut child,
            theme,
            egui_phosphor::regular::ROWS_PLUS_BOTTOM,
            "Insert row below",
            false,
            26.0,
            14.0,
        )
        .clicked()
        {
            if let Some(tx) = edit_ops::table_insert_row(text, table, row, true) {
                edits.push(tx);
            }
        }
        let can_delete_row = row.is_some();
        child.add_enabled_ui(can_delete_row, |ui| {
            if widgets::icon_button_danger(
                ui,
                theme,
                egui_phosphor::regular::ROWS,
                "Delete row",
                26.0,
                15.0,
            )
            .clicked()
            {
                if let Some(r) = row {
                    if let Some(tx) = edit_ops::table_delete_row(text, table, r) {
                        edits.push(tx);
                    }
                }
            }
        });
        widgets::v_separator(&mut child, theme);
        if widgets::icon_button_sized(
            &mut child,
            theme,
            egui_phosphor::regular::COLUMNS_PLUS_LEFT,
            "Insert column left",
            false,
            26.0,
            14.0,
        )
        .clicked()
        {
            if let Some(tx) = edit_ops::table_insert_column(text, table, col, false) {
                edits.push(tx);
            }
        }
        if widgets::icon_button_sized(
            &mut child,
            theme,
            egui_phosphor::regular::COLUMNS_PLUS_RIGHT,
            "Insert column right",
            false,
            26.0,
            14.0,
        )
        .clicked()
        {
            if let Some(tx) = edit_ops::table_insert_column(text, table, col, true) {
                edits.push(tx);
            }
        }
        child.add_enabled_ui(cols > 1, |ui| {
            if widgets::icon_button_danger(
                ui,
                theme,
                egui_phosphor::regular::COLUMNS,
                "Delete column",
                26.0,
                15.0,
            )
            .clicked()
            {
                if let Some(tx) = edit_ops::table_delete_column(text, table, col) {
                    edits.push(tx);
                }
            }
        });
        widgets::v_separator(&mut child, theme);
        let current_align = table
            .alignments
            .get(col)
            .copied()
            .unwrap_or(Alignment::None);
        for (align, icon, tip) in [
            (
                Alignment::Left,
                egui_phosphor::regular::TEXT_ALIGN_LEFT,
                "Align left",
            ),
            (
                Alignment::Center,
                egui_phosphor::regular::TEXT_ALIGN_CENTER,
                "Align center",
            ),
            (
                Alignment::Right,
                egui_phosphor::regular::TEXT_ALIGN_RIGHT,
                "Align right",
            ),
        ] {
            if widgets::icon_button_sized(
                &mut child,
                theme,
                icon,
                tip,
                current_align == align,
                26.0,
                14.0,
            )
            .clicked()
            {
                if let Some(tx) = edit_ops::table_set_alignment(text, table, col, align) {
                    edits.push(tx);
                }
            }
        }
        ui.add_space(4.0);
    }

    let table_top = ui.cursor().min.y;
    let y = table_top + geometry.total_height;
    let row_count = geometry.row_count();
    let clip = ui.clip_rect();
    let visible = geometry.visible_row_range(table_top, clip);
    let active_row = match state.active_cell {
        Some((None, _)) => Some(0usize),
        Some((Some(r), _)) => Some(r + 1),
        None => None,
    };

    let mut edit_rect: Option<Rect> = None;
    let mut selection = None;
    let mut cell_rects: Vec<(Option<usize>, usize, Rect)> = Vec::new();

    for row_idx in 0..row_count {
        let row_in_clip = visible.contains(&row_idx);
        let active_in_row = active_row == Some(row_idx);
        if !row_in_clip && !active_in_row {
            continue;
        }
        let row_ref = if row_idx == 0 {
            None
        } else {
            Some(row_idx - 1)
        };
        let Some(r) = row_cells(table, row_ref) else {
            continue;
        };
        let is_header = row_ref.is_none();
        let base = if is_header { &header_base } else { &body_base };
        let row_y = table_top + geometry.row_top(row_idx);
        let row_h = geometry.row_height(row_idx);
        let mut x = start.x;
        for (c, &col_width) in col_w.iter().enumerate() {
            let cell_rect = Rect::from_min_size(Pos2::new(x, row_y), Vec2::new(col_width, row_h));
            let is_active = state.active_cell == Some((row_ref, c));
            let cell_model = r.cells.get(c);
            if row_in_clip || is_active {
                cell_rects.push((row_ref, c, cell_rect));
                let bg = if is_active {
                    p.bg_selected
                } else if is_header {
                    p.table_header
                } else {
                    p.bg_editor
                };
                ui.painter().rect_filled(cell_rect, 0.0, bg);
                if is_header && row_in_clip {
                    // Rounded top corners on the header row.
                    ui.painter().rect_filled(
                        Rect::from_min_size(cell_rect.min, Vec2::new(cell_rect.width(), 1.0)),
                        0.0,
                        bg,
                    );
                }
                let align = table.alignments.get(c).copied().unwrap_or(Alignment::None);
                if is_active {
                    let inner = cell_rect.shrink2(Vec2::new(pad_x - 4.0, 2.0));
                    let mut child = ui.new_child(
                        UiBuilder::new()
                            .max_rect(inner)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    let edit_id =
                        egui::Id::new(("liltmd-table-cell", block.range.start, row_ref, c));
                    if state.focus_requested {
                        if let Some((s, e)) = state.restore_selection.take() {
                            let mut st = egui::TextEdit::load_state(child.ctx(), edit_id)
                                .unwrap_or_default();
                            let range = egui::text_selection::CCursorRange::two(
                                egui::text::CCursor::new(s),
                                egui::text::CCursor::new(e),
                            );
                            st.cursor.set_char_range(Some(range));
                            st.store(child.ctx(), edit_id);
                        }
                    }
                    let had_focus = child.memory(|m| m.has_focus(edit_id));
                    let edit = egui::TextEdit::singleline(&mut state.buffer)
                        .id(edit_id)
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::symmetric(4, 2))
                        .font(FontId::new(base.size, typo.body_bold_family()))
                        .text_color(p.text_primary)
                        .align(cell_align2(align))
                        .desired_width((col_width - pad_x * 2.0).max(40.0))
                        .lock_focus(true);
                    let out = edit.show(&mut child);
                    if state.focus_requested {
                        out.response.request_focus();
                        state.focus_requested = false;
                    }
                    edit_rect = Some(cell_rect);
                    selection = cell_model.and_then(|cell| {
                        crate::selection::editor_bytes(&out, &state.buffer, cell.content.start)
                    });
                    // Keyboard navigation.
                    let enter = child.input(|i| i.key_pressed(egui::Key::Enter));
                    let tab = child.input(|i| i.key_pressed(egui::Key::Tab));
                    let escape = child.input(|i| i.key_pressed(egui::Key::Escape));
                    let focused_for_nav = had_focus || out.response.has_focus();
                    if escape {
                        state.clear_cell = true;
                    } else if (enter || tab) && focused_for_nav {
                        state.move_to = Some(match (row_ref, c) {
                            (row, col) if col + 1 < cols => (row, col + 1),
                            (None, _) => (table.rows.first().map(|_| 0), 0),
                            (Some(r), _) if r + 1 < table.rows.len() => (Some(r + 1), 0),
                            _ => (Some(table.rows.len().saturating_sub(1)), 0),
                        });
                    }
                } else if row_in_clip {
                    if let Some(cell) = cell_model {
                        let mut galley = table::layout_cell_galley(
                            ui,
                            text,
                            &cell.content,
                            theme,
                            typo,
                            base,
                            col_width - pad_x * 2.0,
                            true,
                        );
                        crate::rich::paint_mirror(
                            ui,
                            &mut galley,
                            mirror.clone(),
                            &cell.content,
                            || {
                                crate::rich::inline_job_mapped(
                                    text,
                                    &cell.content,
                                    theme,
                                    typo,
                                    base,
                                    col_width - pad_x * 2.0,
                                    true,
                                )
                                .1
                            },
                        );
                        let g = galley.size();
                        let gx = cell_text_x(cell_rect, g.x, pad_x, align);
                        let gy = cell_rect.center().y - g.y / 2.0;
                        ui.painter()
                            .with_clip_rect(cell_rect.intersect(ui.clip_rect()))
                            .galley(Pos2::new(gx, gy), galley, base.color);
                        let resp = ui.interact(
                            cell_rect,
                            egui::Id::new(("liltmd-table-hit", block.range.start, row_ref, c)),
                            Sense::click(),
                        );
                        let cell_hovered = resp.hovered();
                        let cell_clicked = resp.clicked();
                        if cell_hovered {
                            ui.painter().rect_filled(
                                cell_rect,
                                0.0,
                                widgets::with_alpha(p.accent, 0x0E),
                            );
                            let _ = resp.on_hover_cursor(egui::CursorIcon::Text);
                        }
                        if cell_clicked {
                            state.active_cell = Some((row_ref, c));
                            let raw = text[cell.content.clone()].to_string();
                            state.buffer = raw.clone();
                            state.original = raw;
                            state.focus_requested = true;
                            state.restore_selection = None;
                            state.clear_cell = false;
                            state.move_to = None;
                            state.base_rev = 1;
                        }
                    }
                }
            }
            x += col_width;
        }
    }
    let table_rect = Rect::from_min_max(
        Pos2::new(start.x, table_top),
        Pos2::new(start.x + table_w, y),
    );

    // Hairlines between rows and outer border.
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    let line_clip = clip.expand(1.0);
    for boundary in 1..=row_count {
        let line_y = table_top + geometry.row_top(boundary) - 0.5;
        if line_y < line_clip.top() || line_y > line_clip.bottom() {
            continue;
        }
        painter.line_segment(
            [
                Pos2::new(start.x, line_y),
                Pos2::new(start.x + table_w, line_y),
            ],
            Stroke::new(1.0, p.table_border),
        );
    }
    painter.rect_stroke(
        table_rect,
        theme.radius(6),
        Stroke::new(1.0, p.table_border),
        StrokeKind::Inside,
    );

    // Reserve the layout space we consumed manually.
    let cursor_now = ui.cursor().min;
    let target_bottom = y + 2.0;
    if cursor_now.y < target_bottom {
        ui.allocate_space(Vec2::new(width, target_bottom - cursor_now.y));
    }

    // Commit cell text changes as a targeted transaction.
    if let Some((row, col)) = state.active_cell {
        if state.buffer != state.original {
            if let Some(tx) = edit_ops::table_set_cell(text, table, row, col, &state.buffer) {
                state.original = state.buffer.clone();
                edits.push(tx);
            }
        }
    }

    // Handle clicks outside the active editor to close it (after other cells
    // may have activated themselves above).
    if let Some(erect) = edit_rect {
        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
            if ui.input(|i| i.pointer.any_click())
                && !erect.contains(pos)
                && !state.clear_cell
                && state.move_to.is_none()
            {
                // Only close if the click did not land on a different cell
                // (which has already switched the active cell).
                let clicked_other = cell_rects.iter().any(|(_, _, r)| r.contains(pos));
                if !clicked_other {
                    state.clear_cell = true;
                }
            }
        }
    }

    // Apply pending navigation / clearing.
    if let Some((row, col)) = state.move_to.take() {
        if let Some(r) = row_cells(table, row).and_then(|r| r.cells.get(col)) {
            state.active_cell = Some((row, col));
            state.buffer = text[r.content.clone()].to_string();
            state.original = state.buffer.clone();
            state.focus_requested = true;
            state.restore_selection =
                Some((state.buffer.chars().count(), state.buffer.chars().count()));
            state.clear_cell = false;
        } else {
            state.clear_cell = true;
        }
    }
    if state.clear_cell {
        state.active_cell = None;
        state.buffer.clear();
        state.original.clear();
        state.clear_cell = false;
        state.restore_selection = None;
    }
    TableOutput {
        selection,
        height: (y - start.y).max(1.0),
        rect: table_rect,
        edits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use liltmd_core::markdown::BlockKind;

    fn cell_rect() -> Rect {
        Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(120.0, 32.0))
    }

    #[test]
    fn header_and_body_cells_follow_column_alignment() {
        let rect = cell_rect();
        assert_eq!(cell_text_x(rect, 40.0, 10.0, Alignment::None), 20.0);
        assert_eq!(cell_text_x(rect, 40.0, 10.0, Alignment::Left), 20.0);
        assert_eq!(cell_text_x(rect, 40.0, 10.0, Alignment::Center), 50.0);
        assert_eq!(cell_text_x(rect, 40.0, 10.0, Alignment::Right), 80.0);
    }

    #[test]
    fn active_cell_editor_matches_column_alignment() {
        assert_eq!(cell_align2(Alignment::None), Align2::LEFT_CENTER);
        assert_eq!(cell_align2(Alignment::Left), Align2::LEFT_CENTER);
        assert_eq!(cell_align2(Alignment::Center), Align2::CENTER_CENTER);
        assert_eq!(cell_align2(Alignment::Right), Align2::RIGHT_CENTER);
    }

    fn parsed_table_pair(text: &str) -> (Block, TableBlock) {
        let parsed = liltmd_core::markdown::parse_markdown(text);
        parsed
            .blocks
            .into_iter()
            .find_map(|block| match &block.kind {
                BlockKind::Table(table) => Some((block.clone(), table.clone())),
                _ => None,
            })
            .expect("table block")
    }

    fn tall_visual_table(rows: usize) -> String {
        let mut text = String::from("| H1 | H2 | H3 |\n| --- | --- | --- |\n");
        for i in 0..rows {
            text.push_str(&format!("| cell {i} alpha | beta {i} | gamma {i} |\n"));
        }
        text
    }

    fn show_frame(
        ctx: &egui::Context,
        theme: &Theme,
        typo: &TypographySettings,
        text: &str,
        block: &Block,
        table: &TableBlock,
        state: &mut TableUiState,
        input: egui::RawInput,
        clip_height: f32,
    ) -> TableOutput {
        let mut out = None;
        let width = 420.0f32;
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_width(width);
            let top = ui.cursor().min;
            ui.set_clip_rect(Rect::from_min_size(top, Vec2::new(width, clip_height)));
            out = Some(show_table(
                ui, theme, typo, text, block, table, state, width, None,
            ));
        });
        output.textures_delta.clear();
        out.expect("table output")
    }

    fn test_context() -> egui::Context {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        ctx
    }

    #[test]
    fn visual_table_lays_out_only_visible_rows_after_first_frame() {
        let ctx = test_context();
        let theme = Theme::new(crate::theme::ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = tall_visual_table(200);
        let (block, table) = parsed_table_pair(&text);
        let mut state = TableUiState::default();
        table::reset_layout_count();
        let first = show_frame(
            &ctx,
            &theme,
            &typo,
            &text,
            &block,
            &table,
            &mut state,
            Default::default(),
            90.0,
        );
        let warm_layouts = table::layout_count();
        assert!(warm_layouts > 200 * 3);

        table::reset_layout_count();
        let second = show_frame(
            &ctx,
            &theme,
            &typo,
            &text,
            &block,
            &table,
            &mut state,
            Default::default(),
            90.0,
        );
        let cached_layouts = table::layout_count();
        assert!(cached_layouts > 0);
        assert!(
            cached_layouts <= 6 * 3,
            "cached frame laid out {cached_layouts} cells for 201 rows"
        );
        assert!(cached_layouts < warm_layouts / 20);
        assert_eq!(first.height, second.height);
        assert_eq!(first.rect, second.rect);
        assert!(second.height > 5000.0);
        assert_eq!(table.rows.len(), 200);
    }

    #[test]
    fn visual_table_tab_and_draft_edits_survive_virtualization() {
        let ctx = test_context();
        let theme = Theme::new(crate::theme::ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = "| A | B |\n| --- | --- |\n| one | two |\n| three | four |\n";
        let (block, table) = parsed_table_pair(text);
        let mut state = TableUiState {
            top_block: 0,
            active_cell: Some((Some(0), 0)),
            buffer: "one".to_string(),
            original: "one".to_string(),
            base_rev: 1,
            focus_requested: true,
            ..Default::default()
        };
        let out = show_frame(
            &ctx,
            &theme,
            &typo,
            text,
            &block,
            &table,
            &mut state,
            Default::default(),
            200.0,
        );
        assert!(out.edits.is_empty());
        assert_eq!(state.active_cell, Some((Some(0), 0)));
        assert!(!state.focus_requested);
        // Let egui apply the focus request and the editor's focus lock filter.
        let out = show_frame(
            &ctx,
            &theme,
            &typo,
            text,
            &block,
            &table,
            &mut state,
            Default::default(),
            200.0,
        );
        assert!(out.edits.is_empty());

        let input = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let out = show_frame(
            &ctx, &theme, &typo, text, &block, &table, &mut state, input, 200.0,
        );
        assert!(out.edits.is_empty());
        assert_eq!(state.active_cell, Some((Some(0), 1)));
        assert_eq!(state.buffer, "two");
        assert_eq!(state.original, "two");
        assert_eq!(state.restore_selection, Some((3, 3)));

        let _ = show_frame(
            &ctx,
            &theme,
            &typo,
            text,
            &block,
            &table,
            &mut state,
            Default::default(),
            200.0,
        );
        state.buffer = "TWO".to_string();
        let out = show_frame(
            &ctx,
            &theme,
            &typo,
            text,
            &block,
            &table,
            &mut state,
            Default::default(),
            200.0,
        );
        assert_eq!(out.edits.len(), 1);
        assert!(out.edits[0].apply_to_string(text).contains("| one | TWO |"));
        assert_eq!(state.original, "TWO");
    }

    #[test]
    fn offscreen_active_cell_keeps_draft_and_commits_edit() {
        let ctx = test_context();
        let theme = Theme::new(crate::theme::ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = tall_visual_table(200);
        let (block, table) = parsed_table_pair(&text);
        let original = text[table.rows[150].cells[0].content.clone()].to_string();
        let mut state = TableUiState {
            top_block: 0,
            active_cell: Some((Some(150), 0)),
            buffer: "draft at row 150".to_string(),
            original,
            base_rev: 1,
            ..Default::default()
        };
        let out = show_frame(
            &ctx,
            &theme,
            &typo,
            &text,
            &block,
            &table,
            &mut state,
            Default::default(),
            80.0,
        );
        assert_eq!(state.active_cell, Some((Some(150), 0)));
        assert_eq!(state.buffer, "draft at row 150");
        assert_eq!(out.edits.len(), 1);
        let applied = out.edits[0].apply_to_string(&text);
        assert!(applied.contains("| draft at row 150 | beta 150 | gamma 150 |"));
        assert_eq!(state.original, "draft at row 150");
    }
}
