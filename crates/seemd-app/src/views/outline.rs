//! Document outline: heading navigation with indentation by level.

use eframe::egui::{
    self, Align2, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::doc::OpenDoc;
use crate::fonts;
use crate::sync::SyncState;
use crate::theme::Theme;

/// Render the outline pane. Returns `Some(byte_offset)` when the user clicked
/// a heading, so the app can navigate every view to it.
pub fn show(ui: &mut Ui, theme: &Theme, doc: &OpenDoc, sync: &SyncState) -> Option<usize> {
    let p = &theme.palette;
    ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_panel);
    let mut navigate = None;

    let outline = &doc.parsed.outline;
    let anchor = sync.anchor_byte;

    egui::ScrollArea::vertical()
        .id_salt(("outline-scroll", doc.doc.id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.add_space(14.0);
                crate::widgets::section_label(ui, theme, "Outline");
            });
            ui.add_space(6.0);
            if outline.is_empty() {
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(egui_phosphor::regular::LIST_BULLETS)
                            .font(crate::widgets::phosphor(22.0))
                            .color(p.text_disabled),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("No headings yet")
                            .font(FontId::new(fonts::fs(12.5), fonts::ui_medium()))
                            .color(p.text_secondary),
                    );
                    ui.add_space(2.0);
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
                let indent = 12.0 + (heading.level.saturating_sub(1) as f32) * 11.0;
                let row_h = 27.0;
                let (rect, response) =
                    ui.allocate_exact_size(Vec2::new(width, row_h), Sense::click());
                let active = i == active_idx;
                let hovered = response.hovered();
                if active {
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            Pos2::new(6.0, rect.top() + 1.0),
                            Pos2::new(rect.right() - 6.0, rect.bottom() - 1.0),
                        ),
                        theme.radius(theme.metrics.radius_sm),
                        p.bg_selected,
                    );
                    ui.painter().rect_filled(
                        Rect::from_min_size(
                            Pos2::new(6.0, rect.top() + 5.0),
                            Vec2::new(2.5, row_h - 10.0),
                        ),
                        2.0,
                        p.accent,
                    );
                } else if hovered {
                    ui.painter().rect_filled(
                        Rect::from_min_max(
                            Pos2::new(6.0, rect.top() + 1.0),
                            Pos2::new(rect.right() - 6.0, rect.bottom() - 1.0),
                        ),
                        theme.radius(theme.metrics.radius_sm),
                        p.bg_hover,
                    );
                }

                let color = if active {
                    p.text_primary
                } else if hovered {
                    p.text_primary
                } else {
                    p.text_secondary
                };
                // Level marker: small accent dot for H1/H2, dash otherwise.
                let marker_x = rect.left() + indent - 6.0;
                if heading.level <= 2 {
                    let r = if heading.level == 1 { 2.6 } else { 1.8 };
                    ui.painter().circle_filled(
                        Pos2::new(marker_x, rect.center().y),
                        r,
                        if active { p.accent } else { p.text_tertiary },
                    );
                } else {
                    ui.painter().line_segment(
                        [
                            Pos2::new(marker_x - 2.5, rect.center().y),
                            Pos2::new(marker_x + 2.5, rect.center().y),
                        ],
                        Stroke::new(1.2, p.text_tertiary),
                    );
                }

                let font = FontId::new(
                    match heading.level {
                        1 => 13.5,
                        2 => 13.0,
                        _ => 12.5,
                    },
                    match heading.level {
                        1 => fonts::ui_semibold(),
                        2 => fonts::ui_medium(),
                        _ => fonts::ui(),
                    },
                );
                let max_w = (rect.right() - 12.0 - (rect.left() + indent)).max(40.0);
                let galley = ui
                    .painter()
                    .layout(heading.text.clone(), font, color, max_w);
                let y = rect.center().y - galley.size().y / 2.0;
                ui.painter()
                    .galley(Pos2::new(rect.left() + indent, y), galley, color);
                let _ = Align2::LEFT_CENTER;
                let _ = StrokeKind::Inside;

                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if response.clicked() {
                    navigate = Some(heading.content.start);
                }
            }
            ui.add_space(16.0);
        });

    navigate
}

/// Render a compact horizontal "breadcrumb" of the current heading (used by
/// the status bar).
pub fn current_heading(doc: &OpenDoc, anchor: usize) -> Option<&seemd_core::markdown::Heading> {
    doc.parsed
        .outline
        .iter()
        .rev()
        .find(|h| h.content.start <= anchor)
}
