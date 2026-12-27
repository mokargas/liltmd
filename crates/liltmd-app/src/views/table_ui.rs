//! Direct cell editing and structural operations for Markdown tables in the
//! Visual view: click a cell to edit it, Tab/Enter to move, and a contextual
//! toolbar for rows, columns and alignment.

use std::ops::Range;

use eframe::egui::{
    self, Align, Align2, FontId, Layout, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};
use liltmd_core::edit as edit_ops;
use liltmd_core::markdown::{Alignment, Block, TableBlock, TableRow};
use liltmd_core::Transaction;

use crate::rich::{inline_galley, BaseKind, InlineBase};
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
) -> TableOutput {
    let p = &theme.palette;
    let cols = table.column_count().max(1);
    let pad_x = 10.0;
    let pad_y = 6.0;
    let header_base = InlineBase {
        kind: match typo.doc_font {
            crate::theme::DocFont::Serif => BaseKind::Serif,
            crate::theme::DocFont::Sans => BaseKind::Sans,
            crate::theme::DocFont::Mono => BaseKind::Mono,
        },
        size: typo.doc_font_size * 0.93,
        color: p.text_primary,
        bold: true,
        italic: false,
        line_height: 1.4,
    };
    let body_base = InlineBase {
        bold: false,
        ..header_base.clone()
    };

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

    // Measure natural widths.
    let measure_cells = |ui: &Ui, row: &TableRow, base: &InlineBase| -> Vec<f32> {
        (0..cols)
            .map(|c| match row.cells.get(c) {
                Some(cell) => {
                    inline_galley(
                        ui,
                        text,
                        &cell.content,
                        theme,
                        typo,
                        base,
                        f32::INFINITY,
                        true,
                    )
                    .size()
                    .x
                }
                None => 0.0,
            })
            .collect()
    };
    let mut natural = vec![56.0f32; cols];
    let header_nat = measure_cells(ui, &table.header, &header_base);
    for c in 0..cols {
        natural[c] = natural[c].max(header_nat[c] + pad_x * 2.0);
    }
    for row in &table.rows {
        let nat = measure_cells(ui, row, &body_base);
        for (n, measured) in natural.iter_mut().zip(nat.iter()) {
            *n = n.max(*measured + pad_x * 2.0);
        }
    }
    // Editing needs a comfortable minimum cell width.
    let min_edit_w = 150.0f32;
    for n in natural.iter_mut() {
        *n = n.max(min_edit_w.min(width / cols as f32));
    }
    let total: f32 = natural.iter().sum();
    let mut col_w = natural.clone();
    if total > width {
        let min_w = 64.0;
        let flexible: f32 = col_w.iter().map(|w| (w - min_w).max(0.0)).sum();
        let need = (total - width).min(flexible);
        if flexible > 0.0 {
            for w in col_w.iter_mut() {
                *w -= need * ((*w - min_w).max(0.0) / flexible);
            }
        }
    } else if total < width {
        let extra = width - total;
        for w in col_w.iter_mut() {
            *w += extra * (*w / total.max(1.0));
        }
    }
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
    let mut row_tops: Vec<f32> = Vec::new();
    let mut y = table_top;

    // Collect row data first so heights are known before drawing backgrounds.
    struct RowInfo {
        row: Option<usize>,
        cells: Vec<(Range<usize>, String)>,
        height: f32,
    }
    let mut rows_info: Vec<RowInfo> = Vec::new();
    for (row_idx, row) in std::iter::once(None)
        .chain((0..table.rows.len()).map(Some))
        .enumerate()
    {
        let r = row_cells(table, row).unwrap();
        let base = if row.is_none() {
            &header_base
        } else {
            &body_base
        };
        let mut cells = Vec::with_capacity(cols);
        let mut max_h = 0.0f32;
        for (c, col_width) in col_w.iter().enumerate().take(cols) {
            match r.cells.get(c) {
                Some(cell) => {
                    let galley = inline_galley(
                        ui,
                        text,
                        &cell.content,
                        theme,
                        typo,
                        base,
                        col_width - pad_x * 2.0,
                        true,
                    );
                    max_h = max_h.max(galley.size().y);
                    cells.push((cell.content.clone(), text[cell.content.clone()].to_string()));
                }
                None => cells.push((0..0, String::new())),
            }
        }
        let _ = row_idx;
        rows_info.push(RowInfo {
            row,
            cells,
            height: max_h.max(typo.doc_font_size * 1.4) + pad_y * 2.0,
        });
    }

    let mut edit_rect: Option<Rect> = None;
    let mut cell_rects: Vec<(Option<usize>, usize, Rect)> = Vec::new();

    for info in &rows_info {
        let row_h = info.height;
        row_tops.push(y);
        let mut x = start.x;
        let mut max_cell_bottom = y + row_h;
        for c in 0..cols {
            let cell_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(col_w[c], row_h));
            cell_rects.push((info.row, c, cell_rect));
            let is_header = info.row.is_none();
            let is_active = state.active_cell == Some((info.row, c));
            let bg = if is_active {
                p.bg_selected
            } else if is_header {
                p.table_header
            } else {
                p.bg_editor
            };
            ui.painter().rect_filled(cell_rect, 0.0, bg);
            if is_header {
                // Rounded top corners on the header row.
                ui.painter().rect_filled(
                    Rect::from_min_size(cell_rect.min, Vec2::new(cell_rect.width(), 1.0)),
                    0.0,
                    bg,
                );
            }
            let align = table.alignments.get(c).copied().unwrap_or(Alignment::None);
            let base = if is_header { &header_base } else { &body_base };
            if is_active {
                let inner = cell_rect.shrink2(Vec2::new(pad_x - 4.0, 2.0));
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(inner)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                let edit_id = egui::Id::new(("liltmd-table-cell", block.range.start, info.row, c));
                if state.focus_requested {
                    if let Some((s, e)) = state.restore_selection.take() {
                        let mut st =
                            egui::TextEdit::load_state(child.ctx(), edit_id).unwrap_or_default();
                        let range = egui::text_selection::CCursorRange::two(
                            egui::text::CCursor::new(s),
                            egui::text::CCursor::new(e),
                        );
                        st.cursor.set_char_range(Some(range));
                        st.store(child.ctx(), edit_id);
                    }
                }
                let edit = egui::TextEdit::singleline(&mut state.buffer)
                    .id(edit_id)
                    .frame(egui::Frame::NONE)
                    .margin(egui::Margin::symmetric(4, 2))
                    .font(FontId::new(base.size, typo.body_bold_family()))
                    .text_color(p.text_primary)
                    .align(cell_align2(align))
                    .desired_width((col_w[c] - pad_x * 2.0).max(40.0));
                let out = edit.show(&mut child);
                if state.focus_requested {
                    out.response.request_focus();
                    state.focus_requested = false;
                }
                edit_rect = Some(cell_rect);
                // Keyboard navigation.
                let enter = child.input(|i| i.key_pressed(egui::Key::Enter));
                let tab = child.input(|i| i.key_pressed(egui::Key::Tab));
                let escape = child.input(|i| i.key_pressed(egui::Key::Escape));
                if escape {
                    state.clear_cell = true;
                } else if (enter || tab) && out.response.has_focus() {
                    state.move_to = Some(match (info.row, c) {
                        (row, col) if col + 1 < cols => (row, col + 1),
                        (None, _) => (table.rows.first().map(|_| 0), 0),
                        (Some(r), _) if r + 1 < table.rows.len() => (Some(r + 1), 0),
                        _ => (Some(table.rows.len().saturating_sub(1)), 0),
                    });
                }
                max_cell_bottom = max_cell_bottom.max(cell_rect.bottom());
            } else {
                let Some(cell) = row_cells(table, info.row).and_then(|r| r.cells.get(c)) else {
                    x += col_w[c];
                    continue;
                };
                let galley = inline_galley(
                    ui,
                    text,
                    &cell.content,
                    theme,
                    typo,
                    base,
                    col_w[c] - pad_x * 2.0,
                    true,
                );
                let g = galley.size();
                let gx = cell_text_x(cell_rect, g.x, pad_x, align);
                let gy = cell_rect.center().y - g.y / 2.0;
                ui.painter()
                    .with_clip_rect(cell_rect.intersect(ui.clip_rect()))
                    .galley(Pos2::new(gx, gy), galley, base.color);
                let resp = ui.interact(
                    cell_rect,
                    egui::Id::new(("liltmd-table-hit", block.range.start, info.row, c)),
                    Sense::click(),
                );
                let cell_hovered = resp.hovered();
                let cell_clicked = resp.clicked();
                if cell_hovered {
                    ui.painter()
                        .rect_filled(cell_rect, 0.0, widgets::with_alpha(p.accent, 0x0E));
                    let _ = resp.on_hover_cursor(egui::CursorIcon::Text);
                }
                if cell_clicked {
                    state.active_cell = Some((info.row, c));
                    let (_, raw) = &info.cells[c];
                    state.buffer = raw.clone();
                    state.original = raw.clone();
                    state.focus_requested = true;
                    state.restore_selection = None;
                    state.clear_cell = false;
                    state.move_to = None;
                    state.base_rev = 1;
                }
            }
            x += col_w[c];
        }
        y = max_cell_bottom;
    }
    let table_rect = Rect::from_min_max(
        Pos2::new(start.x, table_top),
        Pos2::new(start.x + table_w, y),
    );

    // Hairlines between rows and outer border.
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    for (i, &top) in row_tops.iter().enumerate().skip(1) {
        let _ = i;
        painter.line_segment(
            [
                Pos2::new(start.x, top - 0.5),
                Pos2::new(start.x + table_w, top - 0.5),
            ],
            Stroke::new(1.0, p.table_border),
        );
    }
    painter.line_segment(
        [
            Pos2::new(start.x, y - 0.5),
            Pos2::new(start.x + table_w, y - 0.5),
        ],
        Stroke::new(1.0, p.table_border),
    );
    painter.rect_stroke(
        table_rect,
        theme.radius(6),
        Stroke::new(1.0, p.table_border),
        StrokeKind::Inside,
    );
    // Header top corners: overlay small rounded fills to clip corners visually.
    let _ = table_w;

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
        height: (y - start.y).max(1.0),
        rect: table_rect,
        edits,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
