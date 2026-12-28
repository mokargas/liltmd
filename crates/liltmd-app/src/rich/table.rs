//! Shared table geometry and bounded per-context layout cache.
//!
//! Table cells are independent inline galleys. Column widths depend on every
//! cell's natural (unwrapped) width, and row heights depend on the final column
//! widths. Computing that once per unchanged table and retaining only numeric
//! geometry (never galleys) lets the Visual and Preview views lay out just the
//! rows visible in the clip rect on each frame.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{self, FontId, Rect, Ui};
use liltmd_core::markdown::{TableBlock, TableRow};

use crate::fonts;
use crate::theme::{DocFont, Theme, TypographySettings};

use super::{inline_galley, inline_galley_with_marks, BaseKind, InlineBase, SearchHighlights};

pub(crate) const PAD_X: f32 = 10.0;
const PAD_Y_VISUAL: f32 = 6.0;
const PAD_Y_PREVIEW: f32 = 7.0;
const MAX_CACHE_ENTRIES: usize = 16;
const CACHE_ID: &str = "liltmd-table-geometry-cache";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TableFlavor {
    Visual,
    Preview,
}

#[derive(Debug, Clone)]
pub(crate) struct TableGeometry {
    pub cols: usize,
    pub col_w: Vec<f32>,
    pub row_heights: Vec<f32>,
    /// Prefix sums of `row_heights` relative to the top of the table:
    /// `row_tops[i]` is the top of row `i`, `row_tops[last]` is the total.
    pub row_tops: Vec<f32>,
    pub total_height: f32,
}

impl TableGeometry {
    pub fn row_count(&self) -> usize {
        self.row_heights.len()
    }

    pub fn row_height(&self, row_idx: usize) -> f32 {
        self.row_heights.get(row_idx).copied().unwrap_or(0.0)
    }

    pub fn row_top(&self, row_idx: usize) -> f32 {
        self.row_tops
            .get(row_idx)
            .copied()
            .unwrap_or(self.total_height)
    }

    /// Rows intersecting the clip rect (in screen coordinates) for a table
    /// whose top edge is at `table_top`.
    pub fn visible_row_range(&self, table_top: f32, clip: Rect) -> Range<usize> {
        let count = self.row_heights.len();
        if count == 0 {
            return 0..0;
        }
        let rel_top = clip.top() - table_top;
        let rel_bottom = clip.bottom() - table_top;
        if rel_bottom <= 0.0 || rel_top >= self.total_height {
            return 0..0;
        }
        // First row whose bottom edge is below the clip top.
        let first = self.row_tops[1..].partition_point(|&end| end <= rel_top);
        // One past the last row whose top edge is above the clip bottom.
        let last_excl = self.row_tops[..count].partition_point(|&top| top < rel_bottom);
        if first >= last_excl {
            0..0
        } else {
            first..last_excl
        }
    }
}

pub(crate) fn table_bases(theme: &Theme, typo: &TypographySettings) -> (InlineBase, InlineBase) {
    let header_base = InlineBase {
        kind: match typo.doc_font {
            DocFont::Serif => BaseKind::Serif,
            DocFont::Sans => BaseKind::Sans,
            DocFont::Mono => BaseKind::Mono,
        },
        size: typo.doc_font_size * 0.93,
        color: theme.palette.text_primary,
        bold: true,
        italic: false,
        line_height: 1.4,
    };
    let body_base = InlineBase {
        bold: false,
        ..header_base.clone()
    };
    (header_base, body_base)
}

/// Build an unmarked cell galley (Visual, and geometry measurement).
pub(crate) fn layout_cell_galley(
    ui: &Ui,
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
) -> Arc<egui::Galley> {
    record_layout();
    inline_galley(
        ui,
        text,
        content,
        theme,
        typo,
        base,
        wrap_width,
        hide_markers,
    )
}

/// Build a cell galley with search marks (Preview).
#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_cell_galley_with_marks(
    ui: &Ui,
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
    marks: Option<&SearchHighlights<'_>>,
) -> Arc<egui::Galley> {
    record_layout();
    inline_galley_with_marks(
        ui,
        text,
        content,
        theme,
        typo,
        base,
        wrap_width,
        hide_markers,
        marks,
    )
}

/// Empty galley used for cells missing from a short table row (Preview).
pub(crate) fn layout_empty_cell_galley(
    ui: &Ui,
    base: &InlineBase,
    theme: &Theme,
) -> Arc<egui::Galley> {
    record_layout();
    let family = fonts::ui();
    let size = base.size;
    let color = theme.palette.text_primary;
    ui.fonts_mut(|f| f.layout_no_wrap(String::new(), FontId::new(size, family), color))
}

#[derive(Debug, Clone)]
struct CacheEntry {
    fingerprint: u64,
    geometry: Arc<TableGeometry>,
    last_used: u64,
}

#[derive(Debug, Default, Clone)]
struct TableCache {
    entries: Vec<CacheEntry>,
    tick: u64,
}

impl TableCache {
    fn next_tick(&mut self) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        self.tick
    }

    fn lookup(&mut self, fingerprint: u64) -> Option<Arc<TableGeometry>> {
        let tick = self.next_tick();
        let entry = self
            .entries
            .iter_mut()
            .find(|e| e.fingerprint == fingerprint)?;
        entry.last_used = tick;
        Some(Arc::clone(&entry.geometry))
    }

    fn store(&mut self, fingerprint: u64, geometry: Arc<TableGeometry>) -> Arc<TableGeometry> {
        let tick = self.next_tick();
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.fingerprint == fingerprint)
        {
            entry.geometry = Arc::clone(&geometry);
            entry.last_used = tick;
            return geometry;
        }
        if self.entries.len() >= MAX_CACHE_ENTRIES {
            if let Some((oldest, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| entry.last_used)
            {
                self.entries.swap_remove(oldest);
            }
        }
        self.entries.push(CacheEntry {
            fingerprint,
            geometry: Arc::clone(&geometry),
            last_used: tick,
        });
        geometry
    }
}

/// Temporarily takes the per-context cache out of egui memory so laying out
/// galleys never locks egui's context data, and restores it on drop (including
/// on unwind).
struct CacheGuard<'a> {
    ctx: &'a egui::Context,
    cache: TableCache,
}

impl<'a> CacheGuard<'a> {
    fn new(ctx: &'a egui::Context) -> Self {
        let cache = ctx.data_mut(|d| {
            let slot = d.get_temp_mut_or_default::<TableCache>(egui::Id::new(CACHE_ID));
            std::mem::take(slot)
        });
        Self { ctx, cache }
    }
}

impl Drop for CacheGuard<'_> {
    fn drop(&mut self) {
        let cache = std::mem::take(&mut self.cache);
        self.ctx.data_mut(|d| {
            *d.get_temp_mut_or_default::<TableCache>(egui::Id::new(CACHE_ID)) = cache;
        });
    }
}

/// Return the cached geometry for a table, computing it when the table
/// content, column width, typography or flavor changed.
pub(crate) fn table_geometry(
    ui: &Ui,
    text: &str,
    table: &TableBlock,
    width: f32,
    theme: &Theme,
    typo: &TypographySettings,
    flavor: TableFlavor,
) -> Arc<TableGeometry> {
    let fingerprint = table_fingerprint(text, table, width, typo, flavor);
    let fingerprint = fnv_u64(fingerprint, ui.ctx().pixels_per_point().to_bits() as u64);
    let mut guard = CacheGuard::new(ui.ctx());
    if let Some(geometry) = guard.cache.lookup(fingerprint) {
        return geometry;
    }
    let geometry = Arc::new(compute_geometry(
        ui, text, table, width, theme, typo, flavor,
    ));
    guard.cache.store(fingerprint, geometry)
}

fn fnv_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

fn fnv_u64(hash: u64, value: u64) -> u64 {
    fnv_bytes(hash, &value.to_le_bytes())
}

fn hash_row(hash: u64, text: &str, row: &TableRow) -> u64 {
    let mut hash = fnv_u64(hash, row.cells.len() as u64);
    for cell in &row.cells {
        let cell_text = text.get(cell.content.clone()).unwrap_or("");
        hash = fnv_u64(hash, cell_text.len() as u64);
        hash = fnv_bytes(hash, cell_text.as_bytes());
    }
    hash
}

/// Fingerprint of everything that affects table geometry. Alignment and theme
/// colours do not change widths/heights, so they are intentionally omitted.
fn table_fingerprint(
    text: &str,
    table: &TableBlock,
    width: f32,
    typo: &TypographySettings,
    flavor: TableFlavor,
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    hash = fnv_u64(hash, width.to_bits() as u64);
    hash = fnv_u64(hash, typo.doc_font_size.to_bits() as u64);
    hash = fnv_u64(hash, typo.density as u64);
    hash = fnv_u64(
        hash,
        match typo.doc_font {
            DocFont::Serif => 0,
            DocFont::Sans => 1,
            DocFont::Mono => 2,
        },
    );
    hash = fnv_u64(hash, flavor as u64);
    hash = fnv_u64(hash, table.column_count() as u64);
    hash = hash_row(hash, text, &table.header);
    for row in &table.rows {
        hash = hash_row(hash, text, row);
    }
    hash
}

fn fit_columns(mut col_w: Vec<f32>, width: f32, min_w: f32) -> Vec<f32> {
    let total: f32 = col_w.iter().sum();
    if total > width {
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
    col_w
}

fn measure_preview_row(
    ui: &Ui,
    text: &str,
    row: &TableRow,
    base: &InlineBase,
    cols: usize,
    theme: &Theme,
    typo: &TypographySettings,
    col_max_nat: &mut [f32],
    empty_h: f32,
) -> f32 {
    let mut max_h = 0.0f32;
    for (c, max_nat) in col_max_nat.iter_mut().enumerate().take(cols) {
        match row.cells.get(c) {
            Some(cell) => {
                let galley = layout_cell_galley(
                    ui,
                    text,
                    &cell.content,
                    theme,
                    typo,
                    base,
                    f32::INFINITY,
                    true,
                );
                let size = galley.size();
                if size.x > *max_nat {
                    *max_nat = size.x;
                }
                if size.y > max_h {
                    max_h = size.y;
                }
            }
            None => {
                if empty_h > max_h {
                    max_h = empty_h;
                }
            }
        }
    }
    max_h + PAD_Y_PREVIEW * 2.0
}

fn compute_geometry(
    ui: &Ui,
    text: &str,
    table: &TableBlock,
    width: f32,
    theme: &Theme,
    typo: &TypographySettings,
    flavor: TableFlavor,
) -> TableGeometry {
    let (header_base, body_base) = table_bases(theme, typo);
    let cols = table.column_count().max(1);
    let mut col_max_nat = vec![0.0f32; cols];
    let mut row_heights = Vec::with_capacity(table.rows.len() + 1);

    match flavor {
        TableFlavor::Preview => {
            let empty_h = layout_empty_cell_galley(ui, &header_base, theme).size().y;
            row_heights.push(measure_preview_row(
                ui,
                text,
                &table.header,
                &header_base,
                cols,
                theme,
                typo,
                &mut col_max_nat,
                empty_h,
            ));
            for row in &table.rows {
                row_heights.push(measure_preview_row(
                    ui,
                    text,
                    row,
                    &body_base,
                    cols,
                    theme,
                    typo,
                    &mut col_max_nat,
                    empty_h,
                ));
            }
        }
        TableFlavor::Visual => {
            let measure_natural = |row: &TableRow, base: &InlineBase, max_nat: &mut [f32]| {
                for (c, column) in max_nat.iter_mut().enumerate().take(cols) {
                    if let Some(cell) = row.cells.get(c) {
                        let galley = layout_cell_galley(
                            ui,
                            text,
                            &cell.content,
                            theme,
                            typo,
                            base,
                            f32::INFINITY,
                            true,
                        );
                        let w = galley.size().x;
                        if w > *column {
                            *column = w;
                        }
                    }
                }
            };
            measure_natural(&table.header, &header_base, &mut col_max_nat);
            for row in &table.rows {
                measure_natural(row, &body_base, &mut col_max_nat);
            }
        }
    }

    let col_w = match flavor {
        TableFlavor::Visual => {
            let mut natural = vec![56.0f32; cols];
            for c in 0..cols {
                natural[c] = natural[c].max(col_max_nat[c] + PAD_X * 2.0);
            }
            // Editing needs a comfortable minimum cell width.
            let min_edit_w = 150.0f32;
            let min_for_width = min_edit_w.min(width / cols as f32);
            for n in natural.iter_mut() {
                *n = n.max(min_for_width);
            }
            fit_columns(natural, width, 64.0)
        }
        TableFlavor::Preview => {
            let mut col_w = vec![60.0f32; cols];
            for c in 0..cols {
                col_w[c] = (col_max_nat[c] + PAD_X * 2.0).max(56.0);
            }
            fit_columns(col_w, width, 56.0)
        }
    };

    if flavor == TableFlavor::Visual {
        for row_idx in 0..=table.rows.len() {
            let (row, base) = if row_idx == 0 {
                (&table.header, &header_base)
            } else {
                (&table.rows[row_idx - 1], &body_base)
            };
            let mut max_h = 0.0f32;
            for (c, &col_width) in col_w.iter().enumerate().take(cols) {
                if let Some(cell) = row.cells.get(c) {
                    let galley = layout_cell_galley(
                        ui,
                        text,
                        &cell.content,
                        theme,
                        typo,
                        base,
                        col_width - PAD_X * 2.0,
                        true,
                    );
                    max_h = max_h.max(galley.size().y);
                }
            }
            row_heights.push(max_h.max(typo.doc_font_size * 1.4) + PAD_Y_VISUAL * 2.0);
        }
    }

    let mut row_tops = Vec::with_capacity(row_heights.len() + 1);
    row_tops.push(0.0f32);
    let mut y = 0.0f32;
    for height in &row_heights {
        y += *height;
        row_tops.push(y);
    }

    TableGeometry {
        cols,
        col_w,
        row_heights,
        row_tops,
        total_height: y,
    }
}

#[cfg(test)]
thread_local! {
    static LAYOUT_COUNT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[inline]
fn record_layout() {
    #[cfg(test)]
    LAYOUT_COUNT.with(|count| count.set(count.get().saturating_add(1)));
}

#[cfg(test)]
pub(crate) fn reset_layout_count() {
    LAYOUT_COUNT.with(|count| count.set(0));
}

#[cfg(test)]
pub(crate) fn layout_count() -> u64 {
    LAYOUT_COUNT.with(|count| count.get())
}

#[cfg(test)]
pub(crate) fn cached_entry_count(ctx: &egui::Context) -> usize {
    ctx.data_mut(|d| {
        d.get_temp::<TableCache>(egui::Id::new(CACHE_ID))
            .map(|cache| cache.entries.len())
            .unwrap_or(0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rich::{render_block_with_marks, CodeCache, RenderCtx, RenderMode};
    use crate::theme::ResolvedTheme;
    use eframe::egui::Vec2;
    use liltmd_core::edit as edit_ops;
    use liltmd_core::markdown::{parse_markdown, Block, BlockKind};

    const LONG_TABLE: &str = "| H1 | H2 | H3 |\n| :--- | :---: | ---: |\n| alpha | beta | gamma |\n| a much longer wrapping cell value with several words | short | middle length text |\n| unicode caf\u{e9} \u{3b1}\u{3b2}\u{3b3} | x | y |\n";

    fn with_ui<T>(ctx: &egui::Context, mut f: impl FnMut(&mut Ui) -> T) -> T {
        let mut out = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            out = Some(f(ui));
        });
        output.textures_delta.clear();
        out.expect("ui result")
    }

    fn parsed_table(text: &str) -> (Block, TableBlock) {
        let parsed = parse_markdown(text);
        parsed
            .blocks
            .into_iter()
            .find_map(|block| match &block.kind {
                BlockKind::Table(table) => Some((block.clone(), table.clone())),
                _ => None,
            })
            .expect("table block")
    }

    fn reference_geometry(
        ui: &Ui,
        text: &str,
        table: &TableBlock,
        width: f32,
        theme: &Theme,
        typo: &TypographySettings,
        flavor: TableFlavor,
    ) -> TableGeometry {
        let (header_base, body_base) = table_bases(theme, typo);
        let cols = table.column_count().max(1);
        let pad_x = 10.0f32;
        let pad_y = match flavor {
            TableFlavor::Visual => 6.0f32,
            TableFlavor::Preview => 7.0f32,
        };
        let galley_for = |row: &TableRow, base: &InlineBase, wrap: f32| -> Vec<f32> {
            (0..cols)
                .map(|c| match row.cells.get(c) {
                    Some(cell) => {
                        let galley =
                            inline_galley(ui, text, &cell.content, theme, typo, base, wrap, true);
                        if wrap.is_infinite() {
                            galley.size().x
                        } else {
                            galley.size().y
                        }
                    }
                    None => 0.0,
                })
                .collect()
        };

        let mut natural = vec![56.0f32; cols];
        if flavor == TableFlavor::Preview {
            let mut col_max = vec![0.0f32; cols];
            let mut widths = |row: &TableRow, base: &InlineBase| {
                for (c, max_nat) in col_max.iter_mut().enumerate().take(cols) {
                    let g = match row.cells.get(c) {
                        Some(cell) => inline_galley(
                            ui,
                            text,
                            &cell.content,
                            theme,
                            typo,
                            base,
                            f32::INFINITY,
                            true,
                        ),
                        None => ui.fonts_mut(|f| {
                            f.layout_no_wrap(
                                String::new(),
                                FontId::new(base.size, fonts::ui()),
                                theme.palette.text_primary,
                            )
                        }),
                    };
                    if g.size().x > *max_nat {
                        *max_nat = g.size().x;
                    }
                }
            };
            widths(&table.header, &header_base);
            for row in &table.rows {
                widths(row, &body_base);
            }
            for (n, max) in natural.iter_mut().zip(col_max.iter()) {
                *n = (*max + pad_x * 2.0).max(56.0);
            }
        } else {
            let header_nat = galley_for(&table.header, &header_base, f32::INFINITY);
            for (n, header) in natural.iter_mut().zip(header_nat.iter()) {
                *n = (*n).max(*header + pad_x * 2.0);
            }
            for row in &table.rows {
                let nat = galley_for(row, &body_base, f32::INFINITY);
                for (n, measured) in natural.iter_mut().zip(nat.iter()) {
                    *n = n.max(*measured + pad_x * 2.0);
                }
            }
            let min_edit_w = 150.0f32;
            for n in natural.iter_mut() {
                *n = n.max(min_edit_w.min(width / cols as f32));
            }
        }
        let total: f32 = natural.iter().sum();
        let mut col_w = natural.clone();
        let min_w = if flavor == TableFlavor::Preview {
            56.0
        } else {
            64.0
        };
        if total > width {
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
        let mut row_heights = Vec::new();
        match flavor {
            TableFlavor::Preview => {
                let empty_h = ui
                    .fonts_mut(|f| {
                        f.layout_no_wrap(
                            String::new(),
                            FontId::new(header_base.size, fonts::ui()),
                            theme.palette.text_primary,
                        )
                    })
                    .size()
                    .y;
                let row_h = |row: &TableRow, base: &InlineBase| {
                    let mut max_h = 0.0f32;
                    for c in 0..cols {
                        let h = match row.cells.get(c) {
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
                                .y
                            }
                            None => empty_h,
                        };
                        max_h = max_h.max(h);
                    }
                    max_h + pad_y * 2.0
                };
                row_heights.push(row_h(&table.header, &header_base));
                for row in &table.rows {
                    row_heights.push(row_h(row, &body_base));
                }
            }
            TableFlavor::Visual => {
                for row_idx in 0..=table.rows.len() {
                    let (row, base) = if row_idx == 0 {
                        (&table.header, &header_base)
                    } else {
                        (&table.rows[row_idx - 1], &body_base)
                    };
                    let mut max_h = 0.0f32;
                    for (c, &col_width) in col_w.iter().enumerate().take(cols) {
                        if let Some(cell) = row.cells.get(c) {
                            let h = inline_galley(
                                ui,
                                text,
                                &cell.content,
                                theme,
                                typo,
                                base,
                                col_width - pad_x * 2.0,
                                true,
                            )
                            .size()
                            .y;
                            max_h = max_h.max(h);
                        }
                    }
                    row_heights.push(max_h.max(typo.doc_font_size * 1.4) + pad_y * 2.0);
                }
            }
        }
        let mut row_tops = vec![0.0f32];
        let mut y = 0.0f32;
        for h in &row_heights {
            y += *h;
            row_tops.push(y);
        }
        TableGeometry {
            cols,
            col_w,
            row_heights,
            row_tops,
            total_height: y,
        }
    }

    #[test]
    fn cached_geometry_matches_reference_across_widths_fonts_and_edits() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let text = LONG_TABLE;
        let (_, table) = parsed_table(text);
        let typo_default = TypographySettings::default();
        let typo_large = TypographySettings {
            doc_font_size: 22.0,
            doc_font: DocFont::Sans,
            ..TypographySettings::default()
        };
        for flavor in [TableFlavor::Visual, TableFlavor::Preview] {
            for width in [260.0f32, 430.0, 820.0] {
                for typo in [&typo_default, &typo_large] {
                    let (cached, reference) = with_ui(&ctx, |ui| {
                        let cached = table_geometry(ui, text, &table, width, &theme, typo, flavor);
                        let reference =
                            reference_geometry(ui, text, &table, width, &theme, typo, flavor);
                        (cached, reference)
                    });
                    assert_eq!(cached.cols, reference.cols);
                    assert_eq!(cached.col_w, reference.col_w, "{flavor:?} {width}");
                    assert_eq!(
                        cached.row_heights, reference.row_heights,
                        "{flavor:?} {width}"
                    );
                    assert_eq!(cached.row_tops, reference.row_tops, "{flavor:?} {width}");
                    assert_eq!(cached.total_height, reference.total_height);
                }
            }
        }

        // Unchanged geometry is reused with zero cell layouts.
        let first = with_ui(&ctx, |ui| {
            table_geometry(
                ui,
                text,
                &table,
                430.0,
                &theme,
                &typo_default,
                TableFlavor::Visual,
            )
        });
        reset_layout_count();
        let second = with_ui(&ctx, |ui| {
            table_geometry(
                ui,
                text,
                &table,
                430.0,
                &theme,
                &typo_default,
                TableFlavor::Visual,
            )
        });
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(layout_count(), 0);

        // Different content at the same offset needs its own geometry.
        let edited_text = edit_ops::table_set_cell(
            text,
            &table,
            Some(1),
            0,
            "wrapped content that changes the natural width dramatically",
        )
        .expect("cell edit")
        .apply_to_string(text);
        let (_, edited_table) = parsed_table(&edited_text);
        let edited = with_ui(&ctx, |ui| {
            table_geometry(
                ui,
                &edited_text,
                &edited_table,
                430.0,
                &theme,
                &typo_default,
                TableFlavor::Visual,
            )
        });
        assert!(!Arc::ptr_eq(&first, &edited));
        assert_ne!(edited.row_heights, first.row_heights);
        // Switching back to the first tab (or undoing) should not remeasure it.
        reset_layout_count();
        let restored = with_ui(&ctx, |ui| {
            table_geometry(
                ui,
                text,
                &table,
                430.0,
                &theme,
                &typo_default,
                TableFlavor::Visual,
            )
        });
        assert_eq!(restored.col_w, first.col_w);
        assert_eq!(layout_count(), 0);
        assert!(cached_entry_count(&ctx) <= MAX_CACHE_ENTRIES);
        let reference = with_ui(&ctx, |ui| {
            reference_geometry(
                ui,
                &edited_text,
                &edited_table,
                430.0,
                &theme,
                &typo_default,
                TableFlavor::Visual,
            )
        });
        assert_eq!(edited.col_w, reference.col_w);
        assert_eq!(edited.row_heights, reference.row_heights);

        // Resizing and font changes each produce fresh exact geometry.
        let resized = with_ui(&ctx, |ui| {
            table_geometry(
                ui,
                text,
                &table,
                300.0,
                &theme,
                &typo_default,
                TableFlavor::Preview,
            )
        });
        let resized_ref = with_ui(&ctx, |ui| {
            reference_geometry(
                ui,
                text,
                &table,
                300.0,
                &theme,
                &typo_default,
                TableFlavor::Preview,
            )
        });
        assert_eq!(resized.col_w, resized_ref.col_w);
        assert_eq!(resized.row_heights, resized_ref.row_heights);
        let font_changed = with_ui(&ctx, |ui| {
            table_geometry(
                ui,
                text,
                &table,
                300.0,
                &theme,
                &typo_large,
                TableFlavor::Preview,
            )
        });
        let font_ref = with_ui(&ctx, |ui| {
            reference_geometry(
                ui,
                text,
                &table,
                300.0,
                &theme,
                &typo_large,
                TableFlavor::Preview,
            )
        });
        assert_eq!(font_changed.col_w, font_ref.col_w);
        assert_eq!(font_changed.row_heights, font_ref.row_heights);
    }

    #[test]
    fn geometry_cache_is_bounded_across_tables() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        for i in 0..(MAX_CACHE_ENTRIES + 8) {
            let text = format!("| H1 | H2 |\n| --- | --- |\n| row {i} | value {i} |\n");
            let (_, table) = parsed_table(&text);
            let _ = with_ui(&ctx, |ui| {
                table_geometry(ui, &text, &table, 430.0, &theme, &typo, TableFlavor::Visual)
            });
        }
        assert!(cached_entry_count(&ctx) <= MAX_CACHE_ENTRIES);
        assert_eq!(cached_entry_count(&ctx), MAX_CACHE_ENTRIES);
    }

    fn tall_table(rows: usize) -> String {
        let mut text = String::from("| H1 | H2 | H3 |\n| --- | --- | --- |\n");
        for i in 0..rows {
            text.push_str(&format!("| cell {i} alpha | beta {i} | gamma {i} |\n"));
        }
        text
    }

    #[test]
    fn preview_table_lays_out_only_visible_rows_after_first_frame() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = tall_table(200);
        let (block, table) = parsed_table(&text);
        let mut code_cache = CodeCache::new();
        let width = 520.0f32;
        let run = |ui: &mut Ui, code_cache: &mut CodeCache| {
            let start = ui.cursor().min;
            ui.set_clip_rect(Rect::from_min_size(start, Vec2::new(width, 90.0)));
            let mut render_ctx = RenderCtx {
                selection: &mut Default::default(),
                theme: &theme,
                typo: &typo,
                mode: RenderMode::Preview,
                column_width: width,
                code_cache,
                quote: false,
                show_markers: false,
            };
            render_block_with_marks(ui, &mut render_ctx, &text, &block, None)
        };
        reset_layout_count();
        let first = with_ui(&ctx, |ui| {
            ui.set_width(width);
            run(ui, &mut code_cache)
        });
        let warm_layouts = layout_count();
        assert!(warm_layouts > 200 * 3);

        reset_layout_count();
        let second = with_ui(&ctx, |ui| {
            ui.set_width(width);
            run(ui, &mut code_cache)
        });
        let cached_layouts = layout_count();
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
    fn preview_table_search_marks_apply_to_visible_cells() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = "| Head | Other |\n| --- | --- |\n| findme | second |\n| third | fourth |\n";
        let (block, _table) = parsed_table(text);
        let match_range = {
            let start = text.find("findme").unwrap();
            start..start + "findme".len()
        };
        let matches = vec![match_range];
        let marks = SearchHighlights::new(&matches, 0, Some(1), 1);
        let width = 420.0f32;
        let mut code_cache = CodeCache::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(width);
            let start = ui.cursor().min;
            ui.set_clip_rect(Rect::from_min_size(start, Vec2::new(width, 200.0)));
            let mut render_ctx = RenderCtx {
                selection: &mut Default::default(),
                theme: &theme,
                typo: &typo,
                mode: RenderMode::Preview,
                column_width: width,
                code_cache: &mut code_cache,
                quote: false,
                show_markers: false,
            };
            let _ = render_block_with_marks(ui, &mut render_ctx, text, &block, Some(&marks));
        });
        output.textures_delta.clear();
        let marked = output.shapes.iter().any(|shape| {
            let egui::Shape::Text(text_shape) = &shape.shape else {
                return false;
            };
            let text = &text_shape.galley.job.text;
            text_shape.galley.job.sections.iter().any(|section| {
                (section.format.background == theme.palette.mark_bg
                    || section.format.background == theme.palette.accent)
                    && section.byte_range.start.0 <= text.find("findme").unwrap_or(usize::MAX)
                    && section.byte_range.end.0 >= text.find("findme").unwrap_or(0) + "findme".len()
                    && text.contains("findme")
            })
        });
        assert!(marked, "visible table cell search mark was not painted");
    }
}
