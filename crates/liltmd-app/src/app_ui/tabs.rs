use super::*;

impl LiltMdApp {
    pub(super) fn show_top_bar(&mut self, ui: &mut Ui) {
        let frame = egui::Frame::new().fill(self.theme.palette.bg_panel);
        egui::Panel::top("liltmd-menubar")
            .exact_size(self.theme.menu_height())
            .frame(frame)
            .show(ui, |ui| self.show_menu_row(ui));
        if !self.docs.is_empty() {
            egui::Panel::top("liltmd-tabbar")
                .exact_size(self.theme.tab_height())
                .frame(frame)
                .show(ui, |ui| self.show_document_tabs(ui));
        }
    }

    fn show_document_tabs(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        let rect = ui.max_rect();
        ui.painter().line_segment(
            [
                Pos2::new(rect.left(), rect.bottom() - 0.5),
                Pos2::new(rect.right(), rect.bottom() - 0.5),
            ],
            Stroke::new(1.0, p.border_subtle),
        );
        let mut switch_to: Option<usize> = None;
        let mut close_doc: Option<usize> = None;
        let u = self.theme.unit();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0 * u;
            ui.add_space(8.0 * u);
            let new_button = self.theme.control_height() + ui.spacing().item_spacing.x + 8.0 * u;
            let tabs_id = Id::new("liltmd-doc-tabs");
            let selection = (self.active, self.docs.len());
            let reveal = ui.data_mut(|data| {
                let last = data.get_temp_mut_or_default(tabs_id.with("selection"));
                std::mem::replace(last, selection) != selection
            });
            ScrollArea::horizontal()
                .id_salt(tabs_id)
                .max_width((ui.available_width() - new_button).max(0.0))
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .auto_shrink([true, true])
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for i in 0..self.docs.len() {
                            let active = i == self.active;
                            let title = self.docs[i].title.clone();
                            let dirty = self.docs[i].is_dirty();
                            let galley = ui.painter().layout_no_wrap(
                                widgets::truncate(&title, 26),
                                FontId::new(
                                    fonts::fs(12.5),
                                    if active {
                                        fonts::ui_semibold()
                                    } else {
                                        fonts::ui_medium()
                                    },
                                ),
                                p.text_primary,
                            );
                            let dot_w = if dirty { 10.0 * u } else { 0.0 };
                            let w =
                                (galley.size().x + 44.0 * u + dot_w).clamp(100.0 * u, 250.0 * u);
                            let tab_h = self.theme.control_height();
                            let (tab_rect, tab_resp) =
                                ui.allocate_exact_size(Vec2::new(w, tab_h), Sense::click());
                            if active && reveal {
                                ui.scroll_to_rect(tab_rect, None);
                            }
                            let hovered = tab_resp.hovered();
                            let radius = CornerRadius {
                                nw: 7,
                                ne: 7,
                                sw: 0,
                                se: 0,
                            };
                            if active {
                                ui.painter().rect_filled(tab_rect, radius, p.bg_editor);
                                // Accent underline marks the active document.
                                ui.painter().rect_filled(
                                    Rect::from_min_size(
                                        Pos2::new(tab_rect.left() + 8.0, tab_rect.bottom() - 2.0),
                                        Vec2::new(tab_rect.width() - 16.0, 2.0),
                                    ),
                                    1.0,
                                    p.accent,
                                );
                            } else if hovered {
                                ui.painter().rect_filled(tab_rect, radius, p.bg_hover);
                            }
                            let mut x = tab_rect.left() + 14.0 * u;
                            if dirty {
                                ui.painter().circle_filled(
                                    Pos2::new(x + 3.0 * u, tab_rect.center().y),
                                    2.8 * u,
                                    p.accent,
                                );
                                x += 10.0 * u;
                            }
                            ui.painter().galley(
                                Pos2::new(x, tab_rect.center().y - galley.size().y / 2.0),
                                galley,
                                if active {
                                    p.text_primary
                                } else if hovered {
                                    p.text_primary
                                } else {
                                    p.text_secondary
                                },
                            );
                            // Close button.
                            let close_rect = Rect::from_center_size(
                                Pos2::new(tab_rect.right() - 16.0 * u, tab_rect.center().y),
                                Vec2::splat(24.0 * u),
                            );
                            let close_resp = ui.interact(
                                close_rect,
                                Id::new(("doc-tab-close", i)),
                                Sense::click(),
                            );
                            let show_close = active || hovered || close_resp.hovered();
                            if show_close {
                                if close_resp.hovered() {
                                    ui.painter().rect_filled(
                                        close_rect,
                                        self.theme.radius(4),
                                        p.bg_active,
                                    );
                                }
                                ui.painter().text(
                                    close_rect.center(),
                                    Align2::CENTER_CENTER,
                                    egui_phosphor::regular::X,
                                    widgets::phosphor(11.0),
                                    if close_resp.hovered() {
                                        p.text_primary
                                    } else {
                                        p.text_tertiary
                                    },
                                );
                            }
                            if close_resp.clicked() {
                                close_doc = Some(i);
                            } else if tab_resp.clicked() {
                                switch_to = Some(i);
                            } else if tab_resp.middle_clicked() {
                                close_doc = Some(i);
                            }
                            if tab_resp.hovered() && !close_resp.hovered() {
                                let full = self.docs[i]
                                    .doc
                                    .path
                                    .as_ref()
                                    .map(|pp| pp.display().to_string())
                                    .unwrap_or_else(|| "Untitled".into());
                                tab_resp.on_hover_text(full);
                            }
                        }
                    });
                });

            if widgets::icon_button(
                ui,
                &self.theme,
                egui_phosphor::regular::PLUS,
                "New document (Ctrl+N)",
                false,
            )
            .clicked()
            {
                self.new_document();
            }
        });

        if let Some(i) = close_doc {
            self.request_close_doc(i);
        } else if let Some(i) = switch_to {
            self.switch_doc(i);
        }
    }

    fn show_menu_row(&mut self, ui: &mut Ui) {
        let u = self.theme.unit();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0 * u;
            ui.add_space(8.0 * u);
            let controls =
                4.0 * (self.theme.control_height() + ui.spacing().item_spacing.x) + 8.0 * u;
            self.show_app_menu(ui, ui.available_width() - controls);

            // Right-aligned global controls.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0 * u);
                if widgets::icon_button(
                    ui,
                    &self.theme,
                    egui_phosphor::regular::GEAR,
                    "Settings (Ctrl+,)",
                    self.settings_open,
                )
                .clicked()
                {
                    self.settings_open = !self.settings_open;
                }
                let (theme_icon, theme_tip) = match self.theme.resolved {
                    crate::theme::ResolvedTheme::Dark => (
                        egui_phosphor::regular::MOON,
                        "Dark theme. Click to switch to light",
                    ),
                    crate::theme::ResolvedTheme::Light => (
                        egui_phosphor::regular::SUN,
                        "Light theme. Click to switch to dark",
                    ),
                };
                if widgets::icon_button(ui, &self.theme, theme_icon, theme_tip, false).clicked() {
                    let next = if self.theme.is_dark() {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    self.set_theme_mode(next, ui.ctx());
                }
                if widgets::icon_button(
                    ui,
                    &self.theme,
                    egui_phosphor::regular::MAGNIFYING_GLASS,
                    "Find (Ctrl+F)",
                    self.sidebar_visible && self.sidebar_tab == SidebarTab::Find,
                )
                .clicked()
                {
                    self.open_find(false);
                }
                if widgets::icon_button(
                    ui,
                    &self.theme,
                    egui_phosphor::regular::ARROW_SQUARE_OUT,
                    "Distraction-free (F11)",
                    false,
                )
                .clicked()
                {
                    self.toggle_focus_mode();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_phosphor::regular as ic;

    #[test]
    fn switching_to_an_overflowing_tab_reveals_its_title() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        for _ in 0..12 {
            app.docs.push(OpenDoc::new_untitled(""));
        }
        app.docs.last_mut().unwrap().title = "Last.md".into();
        let draw = |app: &mut LiltMdApp| {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(680.0);
                app.show_top_bar(ui);
            });
            output.textures_delta.clear();
            let visible = crate::app::painted_text(&output).any(|t| t.galley.text() == "Last.md");
            visible
        };
        assert!(!draw(&mut app));
        app.switch_doc(app.docs.len() - 1);
        assert!((0..20).any(|_| draw(&mut app)));
    }

    #[test]
    fn overflowing_tabs_and_new_document_stay_below_the_menu_and_global_controls() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        for _ in 0..16 {
            app.docs.push(OpenDoc::new_untitled(""));
        }
        for (width, scale, density) in [
            (1100., 1., 1),
            (680., 1., 1),
            (680., 1.3, 2),
            (500., 1.3, 2),
        ] {
            fonts::set_ui_scale(scale);
            app.theme.metrics = crate::theme::Metrics::scaled(scale);
            app.theme.chrome_scale = crate::theme::Theme::density_factor(density);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                app.show_top_bar(ui);
            });
            output.textures_delta.clear();
            let bounds = |label: &str| {
                crate::app::painted_text(&output)
                    .find(|t| t.galley.text() == label)
                    .unwrap_or_else(|| panic!("missing {label} at {width}"))
                    .visual_bounding_rect()
            };
            let title = bounds("Untitled");
            let new_doc = bounds(ic::PLUS);
            assert!(title.top() > bounds("File").bottom());
            assert!(title.left() < app.theme.control_height());
            assert!(title.right() < new_doc.left() && new_doc.right() <= width);
            assert!(title.y_range().contains(new_doc.center().y));
            let menus: &[&str] = if width >= 680. {
                &["File", "Edit", "View", "Format", "Insert", "Help"]
            } else {
                &["File", "More"]
            };
            let mut right = 0.;
            for &label in
                menus
                    .iter()
                    .chain(&[ic::ARROW_SQUARE_OUT, ic::MAGNIFYING_GLASS, ic::GEAR])
            {
                let rect = bounds(label);
                assert!(
                    rect.left() >= right && rect.right() <= width && rect.bottom() < title.top(),
                    "{label} at {rect:?}"
                );
                right = rect.right();
            }
        }
    }
}
