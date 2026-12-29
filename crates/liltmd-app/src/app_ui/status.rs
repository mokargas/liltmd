use super::*;

impl LiltMdApp {
    pub(super) fn update_notice(&self) -> Option<&crate::updates::Release> {
        self.cfg
            .updates
            .notification()
            .filter(|release| self.deferred_update.as_ref() != Some(&release.version))
    }

    pub fn show_status_bar(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, p.bg_panel);
        ui.painter().line_segment(
            [
                Pos2::new(rect.left(), rect.top() + 0.5),
                Pos2::new(rect.right(), rect.top() + 0.5),
            ],
            Stroke::new(1.0, p.border_subtle),
        );
        let u = self.theme.unit();
        let mut details = rect;
        if let Some(release) = self.update_notice() {
            let mut right = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect)
                    .layout(Layout::right_to_left(Align::Center)),
            );
            right.add_space(12.0 * u);
            let link = right
                .link(
                    RichText::new("Update available")
                        .font(FontId::new(fonts::fs(11.0), fonts::ui_medium()))
                        .color(p.accent),
                )
                .on_hover_text(format!("See what’s new in LiltMD {}", release.version));
            details.max.x = (link.rect.left() - 8.0 * u).max(rect.left());
            if link.clicked() {
                self.update_open = true;
            }
        }
        let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(details));
        let Some(doc) = self.docs.get(self.active) else {
            ui.horizontal_centered(|ui| {
                ui.add_space(12.0);
                ui.label(
                    RichText::new("Ready")
                        .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                        .color(p.text_tertiary),
                );
            });
            return;
        };
        let stats = doc.stats;
        let dirty = doc.is_dirty();
        let path_label = doc
            .doc
            .path
            .as_ref()
            .map(|pp| widgets::truncate(&pp.display().to_string(), 48))
            .unwrap_or_else(|| "Untitled".into());
        let eol = if doc.doc.eol() == "\r\n" {
            "CRLF"
        } else {
            "LF"
        };
        let bom = if doc.doc.bom {
            " · UTF-8 BOM"
        } else {
            " · UTF-8"
        };
        let heading =
            views::outline::current_heading(doc, self.sync.anchor_byte).map(|h| h.text.clone());
        let pending =
            doc.parse_pending && doc.parse_started.elapsed() >= Duration::from_millis(250);

        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0 * u;
            ui.add_space(12.0 * u);
            let (dot_color, state_text) = if dirty {
                (p.accent, "Unsaved")
            } else {
                (p.success, "Saved")
            };
            let dot_y = ui.cursor().top() + ui.available_height() * 0.5;
            ui.painter().circle_filled(
                Pos2::new(ui.cursor().left() + 3.0 * u, dot_y),
                3.0 * u,
                dot_color,
            );
            ui.add_space(10.0 * u);
            ui.label(
                RichText::new(state_text)
                    .font(FontId::new(fonts::fs(11.0), fonts::ui_medium()))
                    .color(p.text_secondary),
            );
            ui.label(RichText::new("·").color(p.text_tertiary));
            ui.add(
                egui::Label::new(
                    RichText::new(&path_label)
                        .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                        .color(p.text_tertiary),
                )
                .truncate(),
            );
            if pending && ui.available_width() > 70.0 * u {
                ui.label(
                    RichText::new("·  Parsing…")
                        .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                        .color(p.warning),
                );
            }

            let avail = ui.available_width();
            let stats_font = FontId::new(fonts::fs(11.0), fonts::ui());
            let mono_font = FontId::new(fonts::fs(11.0), fonts::mono());
            let stats_full = format!(
                "{} words  ·  {} lines  ·  {} min read",
                stats.words, stats.lines, stats.reading_minutes
            );
            let stats_compact = format!(
                "{} w  ·  {} l  ·  {} min",
                stats.words, stats.lines, stats.reading_minutes
            );
            let eol_text = format!("{eol}{bom}");
            let heading_text = heading.as_ref().map(|h| widgets::truncate(h, 34));
            let measure = |text: &str, font: &FontId| {
                ui.painter()
                    .layout_no_wrap(text.to_string(), font.clone(), p.text_primary)
                    .size()
                    .x
            };
            let eol_w = measure(&eol_text, &mono_font);
            let stats_w = measure(&stats_full, &stats_font);
            let heading_w = heading_text
                .as_ref()
                .map(|h| measure(h, &stats_font))
                .unwrap_or(0.0);
            let (show_heading, compact) = status_bar_fit(avail, heading_w, stats_w, eol_w, u);
            let stats_text = if compact { stats_compact } else { stats_full };
            let min_stats = measure(&stats_text, &stats_font) + 12.0;
            if avail < min_stats {
                return;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                if avail >= min_stats + eol_w + 24.0 * u {
                    ui.label(
                        RichText::new(eol_text)
                            .font(mono_font)
                            .color(p.text_tertiary),
                    );
                    ui.label(RichText::new("·").color(p.text_tertiary));
                }
                ui.label(
                    RichText::new(stats_text)
                        .font(stats_font)
                        .color(p.text_secondary),
                );
                if show_heading {
                    if let Some(heading) = &heading_text {
                        ui.label(RichText::new("·").color(p.text_tertiary));
                        ui.label(
                            RichText::new(heading)
                                .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                .color(p.text_secondary),
                        );
                    }
                }
                // Frame-time readout is only shown in benchmark mode.
                if self.automation.as_ref().map(|a| a.bench).unwrap_or(false) {
                    ui.label(
                        RichText::new(format!("{:.1} ms/frame", self.last_frame_ms))
                            .font(FontId::new(fonts::fs(11.0), fonts::mono()))
                            .color(p.text_tertiary),
                    );
                }
            });
        });
    }
}

fn status_bar_fit(avail: f32, heading_w: f32, stats_w: f32, eol_w: f32, u: f32) -> (bool, bool) {
    let dot = 6.0 * u;
    let slack = 12.0 + 18.0 * u;
    let base = eol_w + stats_w + dot + slack;
    if base + heading_w + dot <= avail {
        (true, false)
    } else if base <= avail {
        (false, false)
    } else {
        (false, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_notification_fits_alongside_save_state() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        crate::commands::setup_demo(&mut app, "updates", &ctx);
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(680.0);
            ui.set_height(app.theme.status_height());
            app.show_status_bar(ui);
        });
        output.textures_delta.clear();
        let bounds = |label: &str| {
            crate::app::painted_text(&output)
                .find(|t| t.galley.text() == label)
                .unwrap_or_else(|| panic!("missing {label}"))
                .visual_bounding_rect()
        };
        let notice = bounds("Update available");
        assert!(notice.left() > bounds("Untitled").right());
        for text in crate::app::painted_text(&output) {
            if text.galley.text() != "Update available" {
                assert!(
                    text.visual_bounding_rect().right() < notice.left(),
                    "overlap: {}",
                    text.galley.text()
                );
            }
        }
    }

    #[test]
    fn status_bar_drops_heading_then_compacts_stats() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        let title = "Notes from the winter workshop";
        app.docs.push(OpenDoc::new_untitled(&format!("# {title}")));
        app.sync.navigate_to(2);
        for (width, heading, stats) in [
            (900., true, "words"),
            (450., false, "words"),
            (340., false, " w "),
        ] {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                ui.set_height(app.theme.status_height());
                app.show_status_bar(ui);
            });
            output.textures_delta.clear();
            let labels: Vec<_> = crate::app::painted_text(&output)
                .map(|t| t.galley.text())
                .collect();
            assert_eq!(labels.contains(&title), heading, "{width}: {labels:?}");
            assert!(
                labels.iter().any(|l| l.contains(stats)),
                "{width}: {labels:?}"
            );
        }
    }
}
