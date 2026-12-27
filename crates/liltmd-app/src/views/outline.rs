//! Document outline: heading navigation with indentation by level.

use std::sync::{Arc, Weak};

use eframe::egui::{self, CursorIcon, FontId, Pos2, Rect, Sense, Ui, Vec2};
use liltmd_core::markdown::{Heading, ParsedDoc};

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

#[derive(Clone, Default)]
struct OutlineLayout {
    parsed: Weak<ParsedDoc>,
    metrics: [f32; 5],
    rows: Vec<MeasuredHeading>,
    height: f32,
}

#[derive(Clone, Default)]
struct MeasuredHeading {
    text: String,
    level: u8,
    top: f32,
    height: f32,
}

fn label(ui: &Ui, heading: &Heading, u: f32, width: f32) -> (f32, Arc<egui::Galley>) {
    let indent = 6.0 * u + outline_indent(heading.level, u, width);
    let (size, family) = match heading.level {
        1 => (13.5, fonts::ui_semibold()),
        2 => (13.0, fonts::ui_medium()),
        _ => (12.5, fonts::ui()),
    };
    let galley = ui.painter().layout(
        heading.text.clone(),
        FontId::new(fonts::fs(size), family),
        egui::Color32::PLACEHOLDER,
        (width - indent - 12.0 * u).max(40.0),
    );
    (indent, galley)
}

impl OutlineLayout {
    fn update(&mut self, ui: &Ui, doc: &OpenDoc, u: f32, width: f32) {
        let spacing = ui.spacing().item_spacing.y;
        let metrics = [
            width,
            u,
            fonts::ui_scale(),
            ui.ctx().pixels_per_point(),
            spacing,
        ];
        let parsed = Arc::downgrade(&doc.parsed);
        if self.metrics == metrics && self.parsed.ptr_eq(&parsed) {
            return;
        }
        // An edit can shift every byte offset without changing any label.
        // Cache only geometry; always navigate using the current parse.
        self.rows
            .resize_with(doc.parsed.outline.len(), MeasuredHeading::default);
        let mut top = 0.0;
        for (row, heading) in self.rows.iter_mut().zip(&doc.parsed.outline) {
            if self.metrics != metrics || row.level != heading.level || row.text != heading.text {
                let (_, galley) = label(ui, heading, u, width);
                row.height = outline_row_height(27.0 * u, galley.size().y, u);
                row.level = heading.level;
                row.text.clone_from(&heading.text);
            }
            row.top = top;
            top += row.height + spacing;
        }
        self.height = top;
        self.metrics = metrics;
        self.parsed = parsed;
    }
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
    let layout_id = ui.make_persistent_id("outline-layout");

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
                .partition_point(|h| h.content.start <= sync.anchor_byte)
                .saturating_sub(1);

            let width = ui.available_width();
            let mut layout = ui
                .data_mut(|d| d.remove_temp::<OutlineLayout>(layout_id))
                .unwrap_or_default();
            layout.update(ui, doc, u, width);
            let origin = ui.cursor().top();
            let clip = ui.clip_rect().expand(27.0 * u);
            let start = layout
                .rows
                .partition_point(|r| origin + r.top + r.height < clip.top());
            ui.skip_ahead_auto_ids(start);
            if let Some(row) = layout.rows.get(start) {
                ui.add_space(row.top);
            }
            for (i, heading) in outline.iter().enumerate().skip(start) {
                if ui.cursor().top() > clip.bottom() {
                    break;
                }
                let (indent, galley) = label(ui, heading, u, width);
                let row_h = layout.rows[i].height;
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
                let y = rect.center().y - galley.size().y / 2.0;
                ui.painter()
                    .galley(Pos2::new(rect.left() + indent, y), galley, color);

                let response = response.on_hover_cursor(CursorIcon::PointingHand);
                if response.clicked() {
                    navigate = Some(heading.content.start);
                }
            }
            ui.add_space((origin + layout.height - ui.cursor().top()).max(0.0) + 16.0 * u);
            ui.data_mut(|d| d.insert_temp(layout_id, layout));
        });

    navigate
}

/// Render a compact horizontal "breadcrumb" of the current heading (used by
/// the status bar).
pub fn current_heading(doc: &OpenDoc, anchor: usize) -> Option<&Heading> {
    let outline = &doc.parsed.outline;
    let end = outline.partition_point(|h| h.content.start <= anchor);
    outline[..end].last()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_outline_paints_a_window_and_navigates_after_wrapped_text() {
        let text = format!(
            "# {}\n## Destination\n{}# Last\n",
            "wrapped heading ".repeat(4),
            "# Later\n".repeat(500)
        );
        let doc = OpenDoc::new_untitled(&text);
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(crate::theme::ResolvedTheme::Light);
        let frame = |events| {
            let mut target = None;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(180., 260.))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                target = show(ui, &theme, &doc, &SyncState::default());
            });
            output.textures_delta.clear();
            (output, target)
        };
        let (output, _) = frame(vec![]);
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        assert!(labels.len() < 20, "painted {} labels", labels.len());
        assert!(labels[0].galley.rows.len() > 1);
        assert_eq!(labels[1].galley.text(), "Destination");
        let pos = labels[1].pos + labels[1].galley.size() * 0.5;
        let button = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        assert_eq!(frame(vec![button(false)]).1, text.find("Destination"));

        frame(vec![egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: Vec2::new(0., -100_000.),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: Default::default(),
        }]);
        let (bottom, _) = frame(vec![]);
        assert!(bottom.shapes.iter().any(|s| matches!(
            &s.shape, egui::Shape::Text(t) if t.galley.text() == "Last" && s.clip_rect.contains(t.pos)
        )));
    }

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
