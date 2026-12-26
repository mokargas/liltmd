//! Rendered Markdown preview: a read-only, theme-aware document view built on
//! the shared rich-text engine. Blocks are measured and cached so long
//! documents only render what is near the viewport, and the topmost visible
//! block drives synchronized scrolling.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, FontId, Pos2, Sense, Stroke, StrokeKind, Ui, Vec2};
use seemd_core::markdown::{Block, BlockKind};

use crate::doc::{OpenDoc, ParseService};
use crate::fonts;
use crate::rich::{self, BaseKind, InlineBase, RenderCtx, RenderMode};
use crate::sync::{SyncState, ViewKind};
use crate::theme::{Theme, TypographySettings};

/// Render the preview pane.
pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    sync: &mut SyncState,
    _parse_service: &ParseService,
) {
    let p = &theme.palette;
    let pane_rect = ui.max_rect();
    ui.painter().rect_filled(pane_rect, 0.0, p.bg_editor);

    if let Some(byte) = sync.take_pending(ViewKind::Preview) {
        doc.preview.scroll_to_byte = Some(byte);
    }

    let rev = doc.doc.revision();
    if doc.preview.text_rev != rev {
        let mut text = String::new();
        doc.doc.write_to(&mut text);
        doc.preview.text = std::sync::Arc::new(text);
        doc.preview.text_rev = rev;
    }
    // Clear measured heights when the parsed structure changes.
    // Height cache invalidation: parsed model, typography, font and column
    // width. (Cleared before the column width is known below; see measured_key.)

    let parsed = doc.parsed.clone();
    let pane_width = ui.available_width();
    let col_width = (pane_width - 88.0).clamp(260.0, typography.reading_width);
    let layout_key = rich::layout_key(doc.parsed_rev, typography, col_width);
    if doc.preview.measured_key != layout_key || doc.preview.measured_rev != doc.parsed_rev {
        doc.preview.height_cache.clear();
        doc.preview.measured_rev = doc.parsed_rev;
        doc.preview.measured_key = layout_key;
    }
    let left_margin = ((pane_width - col_width) * 0.5).max(24.0);
    let top_pad = 26.0f32;

    // Programmatic scroll target from the previous frame's layout.
    let mut applied_target = false;
    let mut target_offset: Option<f32> = None;
    if let Some(byte) = doc.preview.scroll_to_byte.take() {
        if !doc.preview.positions.is_empty() {
            let idx = doc
                .preview
                .positions
                .partition_point(|(start, _, _)| *start <= byte)
                .saturating_sub(1);
            if let Some((_, top, _)) = doc.preview.positions.get(idx) {
                target_offset = Some((*top - 14.0).max(0.0));
                applied_target = true;
            }
        }
    }

    let scroll_top = doc.preview.last_offset.y;
    let viewport_h = doc
        .preview
        .viewport
        .map(|v| v.height())
        .unwrap_or(ui.available_height());
    let overscan = 700.0f32;

    let scroll_id = egui::Id::new(("preview-scroll", doc.doc.id));
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    if let Some(y) = target_offset {
        scroll = scroll.vertical_scroll_offset(y);
    }

    let text = std::sync::Arc::clone(&doc.preview.text);
    let mut height_cache = std::mem::take(&mut doc.preview.height_cache);
    let mut code_cache = std::mem::take(&mut doc.visual.view.code_cache);
    let mut positions: Vec<(usize, f32, f32)> = Vec::with_capacity(parsed.blocks.len());

    let output = scroll.show(ui, |ui| {
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_editor);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(left_margin);
            ui.vertical(|ui| {
                ui.set_width(col_width);
                ui.add_space(top_pad);
                let mut y = top_pad;
                for (i, block) in parsed.blocks.iter().enumerate() {
                    let prev = if i > 0 {
                        parsed.blocks.get(i - 1)
                    } else {
                        None
                    };
                    let gap = if i == 0 {
                        0.0
                    } else {
                        rich::block_gap(typography, prev.unwrap(), Some(block))
                    };
                    if gap > 0.0 {
                        ui.add_space(gap);
                        y += gap;
                    }
                    let top = y;
                    let est = height_cache
                        .get(&block.range.start)
                        .copied()
                        .unwrap_or_else(|| estimate_block(ui, &text, block, typography, col_width));
                    let visible = top + est >= scroll_top - overscan
                        && top <= scroll_top + viewport_h + overscan;
                    if visible {
                        let h = render_preview_block(
                            ui,
                            theme,
                            typography,
                            &text,
                            block,
                            col_width,
                            &mut code_cache,
                            doc.doc.path.as_deref(),
                        );
                        let h = h.max(1.0);
                        height_cache.insert(block.range.start, h);
                        y += h;
                        positions.push((block.range.start, top, h));
                    } else {
                        ui.add_space(est);
                        y += est;
                        positions.push((block.range.start, top, est));
                        // Remember the estimate so off-screen blocks (notably
                        // measured math) are not re-estimated every frame.
                        height_cache.insert(block.range.start, est);
                    }
                }
                ui.add_space(90.0);
            });
        });
    });

    doc.preview.height_cache = height_cache;
    doc.visual.view.code_cache = code_cache;
    let offset = output.state.offset();
    let viewport = output.inner_rect;
    doc.preview.last_offset = offset;
    doc.preview.viewport = Some(viewport);
    doc.preview.content_height = output.content_size.y;
    doc.preview.last_layout_width = col_width;
    doc.preview.last_rev = rev;
    doc.preview.positions = positions;

    // Report the topmost visible block to the sync controller.
    let delta = (offset.y - scroll_top).abs();
    if !applied_target && delta > 0.75 && !doc.preview.positions.is_empty() {
        let probe = offset.y + 8.0;
        let idx = doc
            .preview
            .positions
            .partition_point(|(_, top, _)| *top <= probe)
            .saturating_sub(1);
        let top_byte = doc
            .preview
            .positions
            .get(idx)
            .map(|(start, _, _)| *start)
            .unwrap_or(0);
        sync.report(ViewKind::Preview, top_byte);
    }
    doc.preview.top_byte = doc
        .preview
        .positions
        .iter()
        .rev()
        .find(|(_, top, _)| *top <= offset.y + 8.0)
        .map(|(start, _, _)| *start)
        .unwrap_or(0);
}

fn render_preview_block(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    text: &str,
    block: &Block,
    col_width: f32,
    code_cache: &mut crate::rich::CodeCache,
    doc_path: Option<&Path>,
) -> f32 {
    // Standalone images get a real image widget instead of a text chip.
    if let BlockKind::Paragraph { content } = &block.kind {
        if let Some(img) = parse_standalone_image(text, content) {
            return render_image_block(ui, theme, typography, &img, col_width, doc_path);
        }
    }
    let mut ctx = RenderCtx {
        theme,
        typo: typography,
        mode: RenderMode::Preview,
        column_width: col_width,
        code_cache,
        quote: false,
        show_markers: false,
    };
    let out = rich::render_block(ui, &mut ctx, text, block);
    let mut h = out.height;
    // Subtle rule under level-1 and level-2 headings for hierarchy.
    if let BlockKind::Heading { level, .. } = &block.kind {
        if *level <= 2 {
            let rect = out.rect;
            let y = rect.bottom() + 3.0;
            ui.painter().line_segment(
                [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                Stroke::new(1.0, theme.palette.border_subtle),
            );
            h += 5.0;
            ui.add_space(5.0);
        }
    }
    h
}

struct ImageRef {
    alt: String,
    url: String,
}

fn parse_standalone_image(text: &str, content: &std::ops::Range<usize>) -> Option<ImageRef> {
    let raw = text.get(content.clone())?.trim();
    if !raw.starts_with("![") || !raw.ends_with(')') {
        return None;
    }
    let close = raw.find("](")?;
    let alt = raw[2..close].to_string();
    let mut url = raw[close + 2..raw.len() - 1].trim().to_string();
    // Strip an optional title: `url "title"`.
    if let Some(idx) = url.find(char::is_whitespace) {
        let rest = url[idx..].trim();
        if rest.starts_with('"') || rest.starts_with('\'') {
            url.truncate(idx);
        }
    }
    Some(ImageRef { alt, url })
}

fn resolve_image_path(doc_path: Option<&Path>, url: &str) -> Option<PathBuf> {
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("data:") {
        return None;
    }
    let decoded = url.replace("%20", " ");
    let p = PathBuf::from(&decoded);
    if p.is_absolute() {
        return Some(p);
    }
    let base = doc_path
        .and_then(|d| d.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    Some(base.join(p))
}

fn file_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

fn render_image_block(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    img: &ImageRef,
    col_width: f32,
    doc_path: Option<&Path>,
) -> f32 {
    let p = &theme.palette;
    let caption = |ui: &mut Ui, text: &str, color: egui::Color32| {
        let galley = ui.painter().layout(
            text.to_string(),
            FontId::new(
                typography.doc_font_size * 0.8,
                fonts::family(fonts::DOC_SERIF_ITALIC),
            ),
            color,
            col_width,
        );
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(col_width, galley.size().y + 4.0), Sense::hover());
        ui.painter().galley(
            Pos2::new(rect.center().x - galley.size().x / 2.0, rect.top() + 2.0),
            galley,
            color,
        );
        rect.height()
    };
    let resolved = resolve_image_path(doc_path, &img.url);
    let exists = resolved.as_ref().map(|pp| pp.exists()).unwrap_or(false);
    if let (Some(path), true) = (resolved, exists) {
        let uri = file_uri(&path);
        let max_w = col_width.min(typography.reading_width);
        let image = egui::Image::new(uri)
            .max_width(max_w)
            .alt_text(img.alt.clone());
        let start = ui.cursor().min;
        ui.vertical_centered(|ui| {
            ui.add(image);
        });
        let end = ui.cursor().min;
        let mut h = (end.y - start.y).max(0.0);
        if !img.alt.is_empty() {
            h += caption(ui, &img.alt, p.text_tertiary);
        }
        return h;
    }
    // Fallback card for missing or remote images.
    let card_h = 54.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(col_width, card_h), Sense::hover());
    ui.painter().rect_filled(rect, theme.radius(6), p.bg_subtle);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        theme.radius(6),
        Stroke::new(1.0, p.border_subtle),
        StrokeKind::Inside,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        egui_phosphor::regular::IMAGE,
        crate::widgets::phosphor(18.0),
        p.accent_text,
    );
    let label = if img.alt.is_empty() {
        img.url.clone()
    } else {
        format!("{} · {}", img.alt, img.url)
    };
    ui.painter().text(
        Pos2::new(rect.left() + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        crate::widgets::truncate(&label, 90),
        FontId::new(typography.doc_font_size * 0.8, fonts::ui()),
        p.text_secondary,
    );
    card_h
}

/// Used by tests: verify the preview supports inline-only base styles.
#[allow(dead_code)]
fn _base_check() -> BaseKind {
    let _ = InlineBase::body;
    BaseKind::Serif
}

/// Height estimate used for off-screen blocks; math is measured with the
/// renderer's own box model so scroll targets and virtualization match paint.
fn estimate_block(
    ui: &Ui,
    text: &str,
    block: &Block,
    typography: &TypographySettings,
    col_width: f32,
) -> f32 {
    if let BlockKind::MathBlock { content, .. } = &block.kind {
        let src = text.get(content.clone()).unwrap_or("");
        return rich::estimate_math_height(ui, src, typography);
    }
    rich::estimate_block_height(text, block, typography, col_width)
}
