//! Shared table geometry and bounded per-context layout cache.
//!
//! Table cells are independent inline galleys. Column widths depend on every
//! cell's natural (unwrapped) width, and row heights depend on the final column
//! widths. Computing that once per unchanged table and retaining only numeric
//! geometry (never galleys) lets the Visual and Preview views lay out just the
//! rows visible in the clip rect on each frame.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{self, FontId, Pos2, Rect, Ui};
use liltmd_core::markdown::{TableBlock, TableRow};

use crate::fonts;
use crate::theme::{Theme, TypographySettings};

use super::{
    inline_galley, inline_galley_with_marks, inline_galley_with_marks_and_links, BaseKind,
    InlineBase, SearchHighlights,
};

pub(crate) const PAD_X: f32 = 10.0;
const PAD_Y_VISUAL: f32 = 6.0;
const PAD_Y_PREVIEW: f32 = 7.0;
const MAX_CACHE_ENTRIES: usize = 16;
const CACHE_ID: &str = "liltmd-table-geometry-cache";
/// Tables up to this many total rows keep the exact full-table layout.
const LARGE_TABLE_ROWS: usize = 256;
const LARGE_TABLE_CELLS: usize = 2_000;
const LARGE_ROW_OVERSCAN: usize = 4;
const LARGE_PIXEL_OVERSCAN: f32 = 180.0;
const SAMPLE_EVEN_ROWS: usize = 4;
const SAMPLE_LONGEST_ROWS: usize = 6;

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
        if count == 0
            || self.row_tops.len() <= count
            || !table_top.is_finite()
            || !clip.top().is_finite()
            || !clip.bottom().is_finite()
            || !self.total_height.is_finite()
        {
            return 0..0;
        }
        let rel_top = clip.top() - table_top;
        let rel_bottom = clip.bottom() - table_top;
        if !rel_top.is_finite() || !rel_bottom.is_finite() {
            return 0..0;
        }
        if rel_bottom <= 0.0 || rel_top >= self.total_height {
            return 0..0;
        }
        // First row whose bottom edge is below the clip top.
        let first = self.row_tops[1..=count].partition_point(|&end| end <= rel_top);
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
        kind: BaseKind::Document,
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

/// Build a cell galley with search marks and Preview link regions.
#[allow(clippy::too_many_arguments)]
pub(crate) fn layout_cell_galley_with_marks_and_links(
    ui: &Ui,
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
    marks: Option<&SearchHighlights<'_>>,
) -> (Arc<egui::Galley>, Vec<super::links::InlineLink>) {
    record_layout();
    inline_galley_with_marks_and_links(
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

/// Progressive state for a large table. Column widths and row-height
/// estimates are computed once from a bounded sample; exact row heights are
/// filled in only for rows entering the viewport window and reused across
/// frames and scroll positions.
#[derive(Debug, Clone)]
struct LargeTableState {
    cols: usize,
    col_w: Vec<f32>,
    estimates: Vec<f32>,
    measured: Vec<f32>,
    preview_empty_h: f32,
}

impl LargeTableState {
    fn snapshot(&self) -> TableGeometry {
        let mut row_heights = Vec::with_capacity(self.estimates.len());
        for (estimate, measured) in self.estimates.iter().zip(self.measured.iter()) {
            let height = if measured.is_finite() {
                *measured
            } else {
                *estimate
            };
            row_heights.push(sanitize_row_height(height));
        }
        assemble_geometry(self.cols, self.col_w.clone(), row_heights)
    }
}

#[derive(Debug, Clone)]
struct CacheEntry {
    fingerprint: u64,
    geometry: Arc<TableGeometry>,
    last_used: u64,
    large: Option<LargeTableState>,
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

    fn find(&mut self, fingerprint: u64) -> Option<usize> {
        let tick = self.next_tick();
        let (index, entry) = self
            .entries
            .iter_mut()
            .enumerate()
            .find(|(_, entry)| entry.fingerprint == fingerprint)?;
        entry.last_used = tick;
        Some(index)
    }

    fn insert(
        &mut self,
        fingerprint: u64,
        geometry: Arc<TableGeometry>,
        large: Option<LargeTableState>,
    ) -> Arc<TableGeometry> {
        let tick = self.next_tick();
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.fingerprint == fingerprint)
        {
            entry.geometry = Arc::clone(&geometry);
            entry.large = large;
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
            large,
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
    if let Some(index) = guard.cache.find(fingerprint) {
        let entry = &mut guard.cache.entries[index];
        if entry.large.is_none() {
            return Arc::clone(&entry.geometry);
        }
        let CacheEntry {
            geometry, large, ..
        } = entry;
        let state = large.as_mut().expect("large state is present");
        let current = Arc::clone(geometry);
        let updated = update_large_geometry(ui, text, table, theme, typo, flavor, state, current);
        if !Arc::ptr_eq(geometry, &updated) {
            *geometry = updated;
        }
        return Arc::clone(geometry);
    }
    if is_large_table(table) {
        let (geometry, state) = build_large_table(ui, text, table, width, theme, typo, flavor);
        return guard.cache.insert(fingerprint, geometry, Some(state));
    }
    let geometry = Arc::new(compute_geometry(
        ui, text, table, width, theme, typo, flavor,
    ));
    guard.cache.insert(fingerprint, geometry, None)
}

fn is_large_table(table: &TableBlock) -> bool {
    let rows = table.rows.len().saturating_add(1);
    if rows > LARGE_TABLE_ROWS {
        return true;
    }
    rows.saturating_mul(table.column_count().max(1)) > LARGE_TABLE_CELLS
}

fn sanitize_row_height(height: f32) -> f32 {
    if height.is_finite() && height > 0.0 {
        height
    } else {
        1.0
    }
}

fn assemble_geometry(cols: usize, col_w: Vec<f32>, row_heights: Vec<f32>) -> TableGeometry {
    let mut row_tops = Vec::with_capacity(row_heights.len() + 1);
    row_tops.push(0.0f32);
    let mut y = 0.0f32;
    for height in &row_heights {
        y += *height;
        if !y.is_finite() {
            y = f32::MAX;
        }
        row_tops.push(y);
    }
    let total_height = if y.is_finite() { y } else { f32::MAX };
    TableGeometry {
        cols,
        col_w,
        row_heights,
        row_tops,
        total_height,
    }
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
    hash = fnv_u64(hash, typo.doc_font as u64);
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

fn table_row_and_base<'a>(
    table: &'a TableBlock,
    row_idx: usize,
    header_base: &'a InlineBase,
    body_base: &'a InlineBase,
) -> Option<(&'a TableRow, &'a InlineBase)> {
    if row_idx == 0 {
        Some((&table.header, header_base))
    } else {
        table.rows.get(row_idx - 1).map(|row| (row, body_base))
    }
}

fn large_column_widths(flavor: TableFlavor, col_max_nat: &[f32], width: f32) -> Vec<f32> {
    let cols = col_max_nat.len().max(1);
    match flavor {
        TableFlavor::Visual => {
            let mut natural = vec![56.0f32; cols];
            for c in 0..cols {
                natural[c] = natural[c].max(col_max_nat[c].max(0.0) + PAD_X * 2.0);
            }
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
                col_w[c] = (col_max_nat[c].max(0.0) + PAD_X * 2.0).max(56.0);
            }
            fit_columns(col_w, width, 56.0)
        }
    }
}

fn select_sample_rows(text: &str, table: &TableBlock, cols: usize, row_count: usize) -> Vec<usize> {
    let mut chosen = vec![0usize];
    let body = table.rows.len();
    if body > 0 {
        chosen.push(1);
        chosen.push(body);
        if body > 1 {
            for step in 1..=SAMPLE_EVEN_ROWS {
                let idx = 1 + step * (body - 1) / SAMPLE_EVEN_ROWS;
                chosen.push(idx.min(body));
            }
        }
        let mut best: Vec<(usize, usize)> = vec![(0, 0); cols];
        for (i, row) in table.rows.iter().enumerate() {
            for (c, slot) in best.iter_mut().enumerate().take(cols) {
                if let Some(cell) = row.cells.get(c) {
                    let len = text.get(cell.content.clone()).map_or(0, str::len);
                    if len > slot.0 {
                        *slot = (len, i + 1);
                    }
                }
            }
        }
        best.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        for (len, idx) in best.into_iter().take(SAMPLE_LONGEST_ROWS) {
            if len > 0 {
                chosen.push(idx);
            }
        }
    }
    chosen.retain(|&idx| idx < row_count);
    chosen.sort_unstable();
    chosen.dedup();
    chosen
}

fn char_width_em(c: char) -> f32 {
    match c {
        ' ' => 0.30,
        'm' | 'w' | 'M' | 'W' | '@' | '%' | '&' => 0.85,
        'i' | 'l' | 'I' | 'j' | 't' | 'f' | 'r' => 0.32,
        'A'..='Z' => 0.68,
        'a'..='z' | '0'..='9' => 0.51,
        '.' | ',' | '\'' | '"' | ':' | ';' | '|' | '!' | '(' | ')' | '[' | ']' | '-' | '/'
        | '\\' | '?' => 0.36,
        c if !c.is_ascii() => {
            if c.is_whitespace() {
                0.5
            } else {
                1.05
            }
        }
        _ => 0.58,
    }
}

/// Cheap width estimate used only to guess offscreen row heights. Visible
/// rows are always measured exactly with the real inline layout.
fn estimate_inline_width(raw: &str, base_size: f32, bold: bool) -> f32 {
    let mut em = 0.0f32;
    let mut i = 0usize;
    while i < raw.len() {
        let Some(ch) = raw[i..].chars().next() else {
            break;
        };
        let len = ch.len_utf8();
        match ch {
            '*' | '_' | '~' | '`' => {
                i += len;
                continue;
            }
            '\\' => {
                i += len;
                if let Some(next) = raw[i..].chars().next() {
                    em += char_width_em(next);
                    i += next.len_utf8();
                }
                continue;
            }
            ']' if raw[i + len..].starts_with('(') => {
                i += len + 1;
                let mut depth = 1usize;
                while i < raw.len() {
                    let Some(c) = raw[i..].chars().next() else {
                        break;
                    };
                    i += c.len_utf8();
                    if c == '(' {
                        depth += 1;
                    } else if c == ')' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                continue;
            }
            _ => {}
        }
        em += char_width_em(ch);
        i += len;
    }
    em * base_size * if bold { 1.06 } else { 1.0 }
}

fn has_uncertain_inline(raw: &str) -> bool {
    raw.contains('\n') || raw.contains("![") || raw.contains('<')
}

#[allow(clippy::too_many_arguments)]
fn measure_large_row_height(
    ui: &Ui,
    text: &str,
    row: &TableRow,
    base: &InlineBase,
    cols: usize,
    theme: &Theme,
    typo: &TypographySettings,
    flavor: TableFlavor,
    col_w: &[f32],
    preview_empty_h: f32,
) -> f32 {
    match flavor {
        TableFlavor::Preview => {
            let mut max_h = 0.0f32;
            for c in 0..cols {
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
                        max_h = max_h.max(galley.size().y);
                    }
                    None => max_h = max_h.max(preview_empty_h),
                }
            }
            max_h + PAD_Y_PREVIEW * 2.0
        }
        TableFlavor::Visual => {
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
            max_h.max(typo.doc_font_size * 1.4) + PAD_Y_VISUAL * 2.0
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_large_table(
    ui: &Ui,
    text: &str,
    table: &TableBlock,
    width: f32,
    theme: &Theme,
    typo: &TypographySettings,
    flavor: TableFlavor,
) -> (Arc<TableGeometry>, LargeTableState) {
    let width = if width.is_finite() && width > 0.0 {
        width
    } else {
        560.0
    };
    let (header_base, body_base) = table_bases(theme, typo);
    let cols = table.column_count().max(1);
    let row_count = table.rows.len() + 1;
    let sample_rows = select_sample_rows(text, table, cols, row_count);
    let mut col_max_nat = vec![0.0f32; cols];
    let mut measured = vec![f32::NAN; row_count];
    let mut estimates = vec![0.0f32; row_count];
    let mut preview_empty_h = 0.0f32;
    let mut preview_typical_h = 0.0f32;
    let mut visual_samples: Vec<(usize, Vec<f32>, f32)> = Vec::new();
    let mut sample_nat_h = 0.0f32;

    match flavor {
        TableFlavor::Preview => {
            let empty_h = layout_empty_cell_galley(ui, &header_base, theme).size().y;
            preview_empty_h = empty_h;
            for &idx in &sample_rows {
                let Some((row, base)) = table_row_and_base(table, idx, &header_base, &body_base)
                else {
                    continue;
                };
                let height = measure_preview_row(
                    ui,
                    text,
                    row,
                    base,
                    cols,
                    theme,
                    typo,
                    &mut col_max_nat,
                    empty_h,
                );
                let height = sanitize_row_height(height);
                measured[idx] = height;
                preview_typical_h = preview_typical_h.max(height);
            }
        }
        TableFlavor::Visual => {
            for &idx in &sample_rows {
                let Some((row, base)) = table_row_and_base(table, idx, &header_base, &body_base)
                else {
                    continue;
                };
                let mut widths = vec![0.0f32; cols];
                let mut max_h = 0.0f32;
                for (c, column) in col_max_nat.iter_mut().enumerate().take(cols) {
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
                        let size = galley.size();
                        widths[c] = size.x;
                        *column = column.max(size.x);
                        max_h = max_h.max(size.y);
                    }
                }
                sample_nat_h = sample_nat_h.max(max_h);
                visual_samples.push((idx, widths, max_h));
            }
        }
    }

    let mut col_w = large_column_widths(flavor, &col_max_nat, width);
    for w in &mut col_w {
        if !w.is_finite() || *w <= 0.0 {
            *w = 56.0;
        }
    }

    match flavor {
        TableFlavor::Preview => {
            let typical = preview_typical_h
                .max(header_base.size * header_base.line_height + PAD_Y_PREVIEW * 2.0);
            for idx in 0..row_count {
                if measured[idx].is_finite() {
                    estimates[idx] = measured[idx];
                    continue;
                }
                let mut height = typical;
                if let Some((row, _)) = table_row_and_base(table, idx, &header_base, &body_base) {
                    let multiline = row.cells.iter().any(|cell| {
                        text.get(cell.content.clone())
                            .is_some_and(|raw| raw.contains('\n'))
                    });
                    if multiline {
                        height = height.max(typical * 2.0);
                    }
                }
                estimates[idx] = sanitize_row_height(height);
            }
        }
        TableFlavor::Visual => {
            let min_inner = typo.doc_font_size * 1.4;
            let base_line_h = body_base.size.max(header_base.size).max(1.0) * body_base.line_height;
            let line_h = sample_nat_h.max(base_line_h).max(1.0);
            let single_line_h = sanitize_row_height(min_inner.max(line_h) + PAD_Y_VISUAL * 2.0);
            for (idx, widths, max_h) in &visual_samples {
                let fits = widths.iter().zip(col_w.iter()).all(|(natural, col_width)| {
                    let wrap = (*col_width - PAD_X * 2.0).max(0.0);
                    *natural + 0.01 <= wrap
                });
                if fits {
                    measured[*idx] =
                        sanitize_row_height((*max_h).max(min_inner) + PAD_Y_VISUAL * 2.0);
                }
            }
            if !measured[0].is_finite() {
                if let Some((row, base)) = table_row_and_base(table, 0, &header_base, &body_base) {
                    let height = measure_large_row_height(
                        ui,
                        text,
                        row,
                        base,
                        cols,
                        theme,
                        typo,
                        flavor,
                        &col_w,
                        preview_empty_h,
                    );
                    measured[0] = sanitize_row_height(height);
                }
            }
            for idx in 0..row_count {
                if measured[idx].is_finite() {
                    estimates[idx] = measured[idx];
                    continue;
                }
                let Some((row, base)) = table_row_and_base(table, idx, &header_base, &body_base)
                else {
                    estimates[idx] = single_line_h;
                    continue;
                };
                let wrap_line_h = base.size.max(1.0) * base.line_height;
                let mut height = single_line_h;
                for (c, &col_width) in col_w.iter().enumerate().take(cols) {
                    let Some(cell) = row.cells.get(c) else {
                        continue;
                    };
                    let raw = text.get(cell.content.clone()).unwrap_or("");
                    let estimated_w = estimate_inline_width(raw, base.size, base.bold);
                    let wrap_w = (col_width - PAD_X * 2.0).max(1.0);
                    let mut lines = if estimated_w > wrap_w {
                        (estimated_w / wrap_w).ceil().max(1.0)
                    } else {
                        1.0
                    };
                    if raw.contains('\n') {
                        lines = lines.max(2.0);
                    } else if has_uncertain_inline(raw) && estimated_w > wrap_w {
                        lines = lines.max(2.0);
                    }
                    let cell_h = (lines * wrap_line_h).max(min_inner) + PAD_Y_VISUAL * 2.0;
                    height = height.max(cell_h);
                }
                estimates[idx] = sanitize_row_height(height);
            }
        }
    }

    let mut state = LargeTableState {
        cols,
        col_w,
        estimates,
        measured,
        preview_empty_h,
    };
    let initial = Arc::new(state.snapshot());
    let geometry = update_large_geometry(ui, text, table, theme, typo, flavor, &mut state, initial);
    (geometry, state)
}

fn large_window_ranges(
    geometry: &TableGeometry,
    table_top: f32,
    clip: Rect,
) -> (Range<usize>, Range<usize>) {
    let count = geometry.row_count();
    let visible = geometry.visible_row_range(table_top, clip);
    if count == 0 || !table_top.is_finite() || !clip.top().is_finite() || !clip.bottom().is_finite()
    {
        return (0..0, visible);
    }
    let expanded = Rect::from_min_max(
        Pos2::new(clip.left(), clip.top() - LARGE_PIXEL_OVERSCAN),
        Pos2::new(clip.right(), clip.bottom() + LARGE_PIXEL_OVERSCAN),
    );
    let range = geometry.visible_row_range(table_top, expanded);
    if range.is_empty() {
        return (0..0, visible);
    }
    let start = range.start.saturating_sub(LARGE_ROW_OVERSCAN);
    let end = range.end.saturating_add(LARGE_ROW_OVERSCAN).min(count);
    (start..end, visible)
}

#[allow(clippy::too_many_arguments)]
fn measure_and_store_row(
    idx: usize,
    ui: &Ui,
    text: &str,
    table: &TableBlock,
    theme: &Theme,
    typo: &TypographySettings,
    flavor: TableFlavor,
    header_base: &InlineBase,
    body_base: &InlineBase,
    state: &mut LargeTableState,
) -> bool {
    if idx >= state.measured.len() || state.measured[idx].is_finite() {
        return false;
    }
    let Some((row, base)) = table_row_and_base(table, idx, header_base, body_base) else {
        return false;
    };
    let height = measure_large_row_height(
        ui,
        text,
        row,
        base,
        state.cols,
        theme,
        typo,
        flavor,
        &state.col_w,
        state.preview_empty_h,
    );
    state.measured[idx] = sanitize_row_height(height);
    true
}

#[allow(clippy::too_many_arguments)]
fn update_large_geometry(
    ui: &Ui,
    text: &str,
    table: &TableBlock,
    theme: &Theme,
    typo: &TypographySettings,
    flavor: TableFlavor,
    state: &mut LargeTableState,
    mut geometry: Arc<TableGeometry>,
) -> Arc<TableGeometry> {
    let (header_base, body_base) = table_bases(theme, typo);
    let table_top = ui.cursor().min.y;
    let clip = ui.clip_rect();
    let row_count = table.rows.len() + 1;
    if state.measured.len() != row_count
        || state.estimates.len() != row_count
        || state.col_w.len() < state.cols
    {
        return geometry;
    }
    let mut iterations = 0usize;
    loop {
        let (window, visible) = large_window_ranges(&geometry, table_top, clip);
        let mut changed = false;
        for range in [window, visible] {
            for idx in range {
                if measure_and_store_row(
                    idx,
                    ui,
                    text,
                    table,
                    theme,
                    typo,
                    flavor,
                    &header_base,
                    &body_base,
                    state,
                ) {
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
        geometry = Arc::new(state.snapshot());
        iterations += 1;
        if iterations >= 16 {
            let mut extra = 0usize;
            loop {
                let visible = geometry.visible_row_range(table_top, clip);
                let mut changed = false;
                for idx in visible {
                    if measure_and_store_row(
                        idx,
                        ui,
                        text,
                        table,
                        theme,
                        typo,
                        flavor,
                        &header_base,
                        &body_base,
                        state,
                    ) {
                        changed = true;
                    }
                }
                if !changed || extra >= 8 {
                    break;
                }
                geometry = Arc::new(state.snapshot());
                extra += 1;
            }
            break;
        }
    }
    geometry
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
            doc_font: crate::theme::DocFont::Sans,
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
            &"wrapped content that changes the natural width dramatically ".repeat(3),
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

    fn large_table_geometry(
        ctx: &egui::Context,
        text: &str,
        table: &TableBlock,
        width: f32,
        theme: &Theme,
        typo: &TypographySettings,
        flavor: TableFlavor,
        clip_height: f32,
        scroll: f32,
    ) -> (Arc<TableGeometry>, Pos2, Rect) {
        let mut out = None;
        let ui_width = if width.is_finite() && width > 0.0 {
            width
        } else {
            200.0
        };
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(ui_width);
            let top = ui.cursor().min;
            let clip = Rect::from_min_size(
                Pos2::new(top.x, top.y + scroll),
                Vec2::new(ui_width, clip_height),
            );
            ui.set_clip_rect(clip);
            let geometry = table_geometry(ui, text, table, width, theme, typo, flavor);
            out = Some((geometry, top, clip));
        });
        output.textures_delta.clear();
        out.expect("large table geometry")
    }

    fn assert_geometry_safe(geometry: &TableGeometry, rows: usize) {
        assert_eq!(geometry.row_count(), rows);
        assert_eq!(geometry.row_tops.len(), rows + 1);
        assert!(geometry.cols > 0);
        assert_eq!(geometry.col_w.len(), geometry.cols);
        for width in &geometry.col_w {
            assert!(
                width.is_finite() && *width > 0.0,
                "bad column width {width}"
            );
        }
        assert!(geometry.total_height.is_finite() && geometry.total_height > 0.0);
        for (i, height) in geometry.row_heights.iter().enumerate() {
            assert!(
                height.is_finite() && *height > 0.0,
                "row {i} height {height}"
            );
        }
        for pair in geometry.row_tops.windows(2) {
            assert!(pair[0] <= pair[1], "row tops must be monotonic");
        }
        assert_eq!(geometry.row_tops[0], 0.0);
        assert!((geometry.row_tops[rows] - geometry.total_height).abs() < 0.1);
    }

    fn bench_like_table(rows: usize) -> String {
        let mut text = String::from(
            "| Area | Owner | Status | Progress | Notes |\n| :--- | :--- | :---: | ---: | :--- |\n",
        );
        for i in 0..rows {
            text.push_str(&format!(
                "| Area {i} | Owner {i} | In progress | {}% | Note **{i}** with `code` |\n",
                i % 101
            ));
        }
        text
    }

    #[test]
    fn large_table_cold_layout_measures_only_sample_and_visible_window() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = bench_like_table(300);
        let (_, table) = parsed_table(&text);
        let rows = table.rows.len() + 1;
        let cols = table.column_count();
        let width = 760.0f32;
        for flavor in [TableFlavor::Visual, TableFlavor::Preview] {
            reset_layout_count();
            let (first, top, clip) = large_table_geometry(
                &ctx, &text, &table, width, &theme, &typo, flavor, 120.0, 0.0,
            );
            let cold_layouts = layout_count();
            assert_geometry_safe(&first, rows);
            assert!(cold_layouts > 0);
            assert!(
                cold_layouts < ((rows * cols) / 6) as u64,
                "{flavor:?} cold frame laid out {cold_layouts} cells for {rows} rows"
            );

            reset_layout_count();
            let (second, _, _) = large_table_geometry(
                &ctx, &text, &table, width, &theme, &typo, flavor, 120.0, 0.0,
            );
            assert!(Arc::ptr_eq(&first, &second));
            assert_eq!(layout_count(), 0, "{flavor:?} cached frame remeasured rows");
            assert_eq!(first.row_heights, second.row_heights);
            assert_eq!(first.total_height, second.total_height);

            let visible = first.visible_row_range(top.y, clip);
            assert!(!visible.is_empty());
            with_ui(&ctx, |ui| {
                let (header_base, body_base) = table_bases(&theme, &typo);
                let empty_h = layout_empty_cell_galley(ui, &header_base, &theme).size().y;
                for row_idx in visible.clone() {
                    let (row, base) =
                        table_row_and_base(&table, row_idx, &header_base, &body_base).expect("row");
                    let actual = measure_large_row_height(
                        ui,
                        &text,
                        row,
                        base,
                        first.cols,
                        &theme,
                        &typo,
                        flavor,
                        &first.col_w,
                        empty_h,
                    );
                    assert!(
                        (actual - first.row_height(row_idx)).abs() < 0.01,
                        "{flavor:?} row {row_idx} height {} != laid out {actual}",
                        first.row_height(row_idx)
                    );
                }
            });
        }
    }

    #[test]
    fn large_single_line_table_keeps_exact_total_height_for_stable_scroll() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = bench_like_table(300);
        let (_, table) = parsed_table(&text);
        let width = 760.0f32;
        reset_layout_count();
        let (cached, top, clip) = large_table_geometry(
            &ctx,
            &text,
            &table,
            width,
            &theme,
            &typo,
            TableFlavor::Visual,
            120.0,
            0.0,
        );
        let cold_layouts = layout_count();
        let reference = with_ui(&ctx, |ui| {
            reference_geometry(ui, &text, &table, width, &theme, &typo, TableFlavor::Visual)
        });
        assert_eq!(cached.col_w, reference.col_w);
        assert_eq!(cached.row_heights.len(), reference.row_heights.len());
        assert!(
            (cached.total_height - reference.total_height).abs() < 0.05,
            "estimated total {} != exact {}",
            cached.total_height,
            reference.total_height
        );
        let visible = cached.visible_row_range(top.y, clip);
        for row_idx in visible {
            assert!((cached.row_height(row_idx) - reference.row_height(row_idx)).abs() < 0.01);
        }
        assert!(cold_layouts < ((cached.row_count() * cached.cols) / 6) as u64);
    }

    #[test]
    fn large_table_scroll_reuses_measured_rows_and_cache_invalidation() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let mut text = String::from("| A | B | C |\n| --- | --- | --- |\n");
        for i in 0..500 {
            if i % 10 == 0 {
                text.push_str(&format!(
                    "| row {i} with a long wrapping description for height variation | b {i} | c {i} |\n"
                ));
            } else {
                text.push_str(&format!("| row {i} | b {i} | c {i} |\n"));
            }
        }
        let (_, table) = parsed_table(&text);
        let width = 360.0f32;
        let rows = table.rows.len() + 1;
        let cols = table.column_count();
        reset_layout_count();
        let (first, _, _) = large_table_geometry(
            &ctx,
            &text,
            &table,
            width,
            &theme,
            &typo,
            TableFlavor::Visual,
            120.0,
            0.0,
        );
        let cold = layout_count();
        assert_geometry_safe(&first, rows);
        assert!(cold < ((rows * cols) / 4) as u64);

        reset_layout_count();
        let (top_again, _, _) = large_table_geometry(
            &ctx,
            &text,
            &table,
            width,
            &theme,
            &typo,
            TableFlavor::Visual,
            120.0,
            0.0,
        );
        assert!(Arc::ptr_eq(&first, &top_again));
        assert_eq!(layout_count(), 0);

        let deep_offset = first.total_height * 0.55;
        reset_layout_count();
        let (deep, _, deep_clip) = large_table_geometry(
            &ctx,
            &text,
            &table,
            width,
            &theme,
            &typo,
            TableFlavor::Visual,
            120.0,
            deep_offset,
        );
        let deep_layouts = layout_count();
        assert_geometry_safe(&deep, rows);
        assert!(deep_layouts > 0);
        assert!(
            deep_layouts < (cols * (LARGE_ROW_OVERSCAN * 2 + 20)) as u64,
            "deep scroll laid out {deep_layouts} cells"
        );
        assert!(!deep.visible_row_range(0.0, deep_clip).is_empty());
        for idx in 0..=1 {
            assert!((deep.row_height(idx) - first.row_height(idx)).abs() < 0.01);
        }

        reset_layout_count();
        let (back_top, _, _) = large_table_geometry(
            &ctx,
            &text,
            &table,
            width,
            &theme,
            &typo,
            TableFlavor::Visual,
            120.0,
            0.0,
        );
        assert_eq!(layout_count(), 0, "scrolling back remeasured rows");
        assert_eq!(back_top.row_heights, deep.row_heights);

        let bottom_offset = deep.total_height - 80.0;
        reset_layout_count();
        let (bottom, _, bottom_clip) = large_table_geometry(
            &ctx,
            &text,
            &table,
            width,
            &theme,
            &typo,
            TableFlavor::Visual,
            120.0,
            bottom_offset,
        );
        assert_geometry_safe(&bottom, rows);
        assert!(layout_count() <= (cols * (LARGE_ROW_OVERSCAN * 2 + 20)) as u64);
        let bottom_visible = bottom.visible_row_range(0.0, bottom_clip);
        assert_eq!(bottom_visible.end, rows);

        let edited_text = edit_ops::table_set_cell(
            &text,
            &table,
            Some(2),
            0,
            &"expanded cell content ".repeat(8),
        )
        .expect("cell edit")
        .apply_to_string(&text);
        let (_, edited_table) = parsed_table(&edited_text);
        reset_layout_count();
        let (edited, _, _) = large_table_geometry(
            &ctx,
            &edited_text,
            &edited_table,
            width,
            &theme,
            &typo,
            TableFlavor::Visual,
            120.0,
            0.0,
        );
        assert!(!Arc::ptr_eq(&first, &edited));
        assert!(layout_count() > 0);
        reset_layout_count();
        let (restored, _, _) = large_table_geometry(
            &ctx,
            &text,
            &table,
            width,
            &theme,
            &typo,
            TableFlavor::Visual,
            120.0,
            0.0,
        );
        assert!(Arc::ptr_eq(&bottom, &restored));
        assert_eq!(restored.col_w, first.col_w);
        assert_eq!(restored.row_height(0), first.row_height(0));
        assert_eq!(layout_count(), 0, "undoing should reuse cached geometry");
        assert!(cached_entry_count(&ctx) <= MAX_CACHE_ENTRIES);
    }

    #[test]
    fn large_table_geometry_safety_with_tiny_width_ragged_and_unicode_cells() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let mut text = String::from("| A | B |\n| --- | --- |\n");
        for i in 0..320 {
            if i % 7 == 0 {
                text.push_str(&format!(
                    "| caf\u{e9} \u{3b1}\u{3b2}\u{3b3} long cell {i} wrapped words here |\n"
                ));
            } else if i % 5 == 0 {
                text.push_str(&format!("|  | \u{1f600} {i} | extra |\n"));
            } else {
                text.push_str(&format!("| value {i} | other {i} |\n"));
            }
        }
        let (_, table) = parsed_table(&text);
        let rows = table.rows.len() + 1;
        for flavor in [TableFlavor::Visual, TableFlavor::Preview] {
            for width in [40.0f32, f32::NAN, f32::INFINITY] {
                let (geometry, top, clip) = large_table_geometry(
                    &ctx, &text, &table, width, &theme, &typo, flavor, 90.0, 0.0,
                );
                assert_geometry_safe(&geometry, rows);
                let visible = geometry.visible_row_range(top.y, clip);
                assert!(visible.end <= rows);
                assert_eq!(geometry.visible_row_range(f32::NAN, clip), 0..0);
                let bad_clip =
                    Rect::from_min_max(Pos2::new(0.0, f32::NAN), Pos2::new(10.0, f32::INFINITY));
                assert_eq!(geometry.visible_row_range(0.0, bad_clip), 0..0);
                assert_eq!(geometry.row_height(rows + 10), 0.0);
                assert_eq!(geometry.row_top(rows + 10), geometry.total_height);
            }
        }
    }

    #[test]
    fn large_table_preview_search_marks_apply_to_visible_cells() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = bench_like_table(400);
        let (block, _table) = parsed_table(&text);
        let match_start = text
            .find("Area 0 ")
            .or_else(|| text.find("Area 0"))
            .unwrap();
        let match_range = match_start..match_start + "Area 0".len();
        let matches = vec![match_range];
        let marks = SearchHighlights::new(&matches, 0, Some(1), 1);
        let width = 620.0f32;
        let mut code_cache = CodeCache::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(width);
            let start = ui.cursor().min;
            ui.set_clip_rect(Rect::from_min_size(start, Vec2::new(width, 120.0)));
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
            let _ = render_block_with_marks(ui, &mut render_ctx, &text, &block, Some(&marks));
        });
        output.textures_delta.clear();
        let marked = output.shapes.iter().any(|shape| {
            let egui::Shape::Text(text_shape) = &shape.shape else {
                return false;
            };
            text_shape.galley.job.text.contains("Area 0")
                && text_shape.galley.job.sections.iter().any(|section| {
                    section.format.background == theme.palette.mark_bg
                        || section.format.background == theme.palette.accent
                })
        });
        assert!(
            marked,
            "large preview table visible cell search mark was not painted"
        );
    }

    #[test]
    fn large_visual_table_offscreen_draft_commits_after_progressive_layout() {
        use crate::views::table_ui::{show_table, TableUiState};

        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let text = bench_like_table(400);
        let (block, table) = parsed_table(&text);
        let original = text[table.rows[300].cells[0].content.clone()].to_string();
        let mut state = TableUiState {
            top_block: 0,
            active_cell: Some((Some(300), 0)),
            buffer: "draft in large table".to_string(),
            original,
            base_rev: 1,
            ..Default::default()
        };
        let width = 760.0f32;
        reset_layout_count();
        let mut out = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(width);
            let top = ui.cursor().min;
            ui.set_clip_rect(Rect::from_min_size(top, Vec2::new(width, 120.0)));
            out = Some(show_table(
                ui, &theme, &typo, &text, &block, &table, &mut state, width, None,
            ));
        });
        output.textures_delta.clear();
        let out = out.expect("table output");
        assert_eq!(state.active_cell, Some((Some(300), 0)));
        assert_eq!(state.buffer, "draft in large table");
        assert_eq!(out.edits.len(), 1);
        let applied = out.edits[0].apply_to_string(&text);
        assert!(applied.contains("| draft in large table | Owner 300 |"));
        assert_eq!(state.original, "draft in large table");
        assert!(layout_count() < ((table.rows.len() + 1) * table.column_count() / 4) as u64);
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
