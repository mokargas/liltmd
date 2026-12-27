//! Document outline: heading navigation with indentation by level.

use eframe::egui::{self, CursorIcon, FontId, Pos2, Rect, Sense, Ui, Vec2};

use crate::doc::OpenDoc;
use crate::fonts;
use crate::sync::SyncState;
use crate::theme::Theme;

fn outline_indent(level: u8, u: f32, width: f32) -> f32 {
    let raw = (12.0 + level.saturating_sub(1) as f32 * 11.0) * u;
    raw.min((width * 0.36).max(12.0 * u))
}

fn outline_row_height(base: f32, galley_h: f32, u: f32) -> f32 {
    base.max(galley_h + 10.0 * u)
}

/// Render the outline pane. Returns `Some(byte_offset)` when the user clicked
/// a heading, so the app can navigate every view to it.
pub fn show(ui: &mut Ui, theme: &Theme, doc: &OpenDoc, sync: &SyncState) -> Option<usize> {
    let p = &theme.palette;
    let u = theme.unit();
    ui.painter()
        .rect_filled(ui.available_rect_before_wrap(), 0.0, p.bg_panel);
    let mut navigate = None;

    let outline = &doc.parsed.outline;
    let anchor = sync.anchor_byte;

    egui::ScrollArea::vertical()
        .id_salt(("outline-scroll", doc.doc.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0 * u);
            if outline.is_empty() {
                ui.add_space(22.0 * u);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(egui_phosphor::regular::LIST_BULLETS)
                            .font(crate::widgets::phosphor(22.0))
                            .color(p.text_disabled),
                    );
                    ui.add_space(6.0 * u);
                    ui.label(
                        egui::RichText::new("No headings yet")
                            .font(FontId::new(fonts::fs(12.5), fonts::ui_medium()))
                            .color(p.text_secondary),
                    );
                    ui.add_space(2.0 * u);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "Headings you add will appear here for quick navigation.",
                            )
                            .font(FontId::new(fonts::fs(11.5), fonts::ui()))
                            .color(p.text_tertiary),
                        )
                        .wrap(),
                    );
                });
                return;
            }

            // The currently active heading is the last one at or before the
            // shared scroll anchor.
            let active_idx = outline
                .iter()
                .rposition(|h| h.content.start <= anchor)
                .unwrap_or(0);

            let width = ui.available_width();
            for (i, heading) in outline.iter().enumerate() {
                let indent = 6.0 * u + outline_indent(heading.level, u, width);
                let font_size = match heading.level {
                    1 => 13.5,
                    2 => 13.0,
                    _ => 12.5,
                };
                let font = FontId::new(
                    fonts::fs(font_size),
                    match heading.level {
                        1 => fonts::ui_semibold(),
                        2 => fonts::ui_medium(),
                        _ => fonts::ui(),
                    },
                );
                let max_w = (width - indent - 12.0 * u).max(40.0);
                let galley = ui.painter().layout(
                    heading.text.clone(),
                    font.clone(),
                    p.text_secondary,
                    max_w,
                );
                let row_h = outline_row_height(27.0 * u, galley.size().y, u);
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, row_h), Sense::click());
                let active = i == active_idx;
                let hovered = response.hovered();
                if active || hovered {
                    ui.painter().rect_filled(
                        rect.shrink2(Vec2::new(6.0 * u, 1.0)),
                        theme.radius(theme.metrics.radius_sm),
                        if active { p.bg_selected } else { p.bg_hover },
                    );
                }
                if active {
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(rect.left() + 6.0 * u, rect.top() + 5.0 * u),
                            Vec2::new(2.5 * u, (row_h - 10.0 * u).max(2.0)),
                        ),
                        2.0,
                        p.accent,
                    );
                }

                let color = if active || hovered {
                    p.text_primary
                } else {
                    p.text_secondary
                };
                let galley = if active || hovered {
                    ui.painter()
                        .layout(heading.text.clone(), font, color, max_w)
                } else {
                    galley
                };
                let y = rect.center().y - galley.size().y / 2.0;
                ui.painter()
                    .galley(Pos2::new(rect.left() + indent, y), galley, color);

                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if response.clicked() {
                    navigate = Some(heading.content.start);
                }
            }
            ui.add_space(16.0 * u);
        });

    navigate
}

/// Render a compact horizontal "breadcrumb" of the current heading (used by
/// the status bar).
pub fn current_heading(doc: &OpenDoc, anchor: usize) -> Option<&liltmd_core::markdown::Heading> {
    doc.parsed
        .outline
        .iter()
        .rev()
        .find(|h| h.content.start <= anchor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indent_scales_with_interface_unit() {
        assert!((outline_indent(1, 1.0, 240.0) - 12.0).abs() < 0.01);
        assert!((outline_indent(3, 1.0, 240.0) - 34.0).abs() < 0.01);
        assert!((outline_indent(3, 1.3, 312.0) - 44.2).abs() < 0.01);
    }

    #[test]
    fn deep_indent_is_capped_on_narrow_sidebars() {
        let indent = outline_indent(6, 1.3, 160.0);
        assert!(indent <= 160.0 * 0.36 + 0.01);
        assert!(indent >= 12.0 * 1.3);
    }

    #[test]
    fn wrapped_headings_get_taller_rows() {
        assert!((outline_row_height(27.0, 14.0, 1.0) - 27.0).abs() < 0.01);
        assert!((outline_row_height(27.0, 36.0, 1.0) - 46.0).abs() < 0.01);
        assert!((outline_row_height(27.0 * 1.3, 48.0, 1.3) - 61.0).abs() < 0.01);
    }
}
