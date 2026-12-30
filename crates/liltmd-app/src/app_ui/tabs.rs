use super::*;

impl LiltMdApp {
    pub(super) fn show_top_bar(&mut self, ui: &mut Ui) {
        let frame = egui::Frame::new().fill(self.theme.palette.bg_panel);
        if !self.docs.is_empty() {
            egui::Panel::top("liltmd-tabbar")
                .exact_size(self.theme.tab_height())
                .frame(frame.fill(self.theme.palette.bg_app))
                .show(ui, |ui| self.show_document_tabs(ui));
        }
        egui::Panel::top("liltmd-menubar")
            .exact_size(self.theme.menu_height())
            .frame(frame)
            .show(ui, |ui| self.show_menu_row(ui));
    }

    fn show_document_tabs(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        let tab_bottom = ui.max_rect().bottom();
        let mut switch_to: Option<usize> = None;
        let mut close_docs = None;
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
                            let title = &self.docs[i].title;
                            let id = tabs_id.with(self.docs[i].doc.id);
                            let dirty = self.docs[i].is_dirty();
                            let galley = ui.painter().layout_no_wrap(
                                widgets::truncate(title, 26),
                                workspace::tab_font(active),
                                Color32::PLACEHOLDER,
                            );
                            let dot_w = if dirty { 10.0 * u } else { 0.0 };
                            let w =
                                (galley.size().x + 44.0 * u + dot_w).clamp(100.0 * u, 250.0 * u);
                            let tab_h = self.theme.control_height();
                            // Keep controls centred, but extend the tab to the panel's separator.
                            let (_, content) = ui.allocate_space(Vec2::new(w, tab_h));
                            let tab_rect = content.with_max_y(tab_bottom);
                            let tab_resp = ui.interact(tab_rect, id, Sense::click());
                            tab_resp.widget_info(|| {
                                egui::WidgetInfo::selected(
                                    egui::WidgetType::Button,
                                    true,
                                    active,
                                    title,
                                )
                            });
                            if active && reveal {
                                ui.scroll_to_rect(tab_rect, None);
                            }
                            let style = workspace::tab_style(
                                &self.theme,
                                active,
                                tab_resp.contains_pointer(),
                            );
                            ui.painter()
                                .rect_filled(tab_rect, style.corner_radius, style.bg_fill);
                            if active {
                                workspace::tab_indicator(ui.painter(), &self.theme, tab_rect);
                            }
                            widgets::focus_ring(ui, &self.theme, content, tab_resp.has_focus());
                            let mut x = tab_rect.left() + 10.0 * u;
                            if dirty {
                                ui.painter().circle_filled(
                                    Pos2::new(x + 3.0 * u, content.center().y),
                                    2.8 * u,
                                    p.accent,
                                );
                                x += 10.0 * u;
                            }
                            ui.painter().galley(
                                Pos2::new(x, content.center().y - galley.size().y / 2.0),
                                galley,
                                style.text_color,
                            );
                            // Close button.
                            let close_rect = Rect::from_center_size(
                                Pos2::new(content.right() - 16.0 * u, content.center().y),
                                Vec2::splat(24.0 * u),
                            );
                            let close_resp =
                                ui.interact(close_rect, id.with("close"), Sense::click());
                            close_resp.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    format!("Close {title}"),
                                )
                            });
                            let show_close = close_resp.hovered() || close_resp.has_focus();
                            if show_close {
                                ui.painter().rect_filled(
                                    close_rect,
                                    self.theme.radius(4),
                                    p.bg_hover,
                                );
                            }
                            ui.painter().text(
                                close_rect.center(),
                                Align2::CENTER_CENTER,
                                egui_phosphor::regular::X,
                                widgets::phosphor(13.0),
                                if show_close {
                                    p.text_primary
                                } else {
                                    p.text_tertiary
                                },
                            );
                            let whole_tab = tab_resp.union(close_resp.clone());
                            egui::Popup::context_menu(&whole_tab)
                                .frame(self.menu_popup_frame())
                                .show(|ui| {
                                    ui.set_width(210.0 * u);
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    let count = self.docs.len();
                                    for (label, range) in [
                                        ("Close tab", i..i + 1),
                                        ("Close tabs to the left", 0..i),
                                        ("Close tabs to the right", i + 1..count),
                                        ("Close all tabs", 0..count),
                                    ] {
                                        if widgets::menu_item(
                                            ui,
                                            &self.theme,
                                            None,
                                            label,
                                            None,
                                            !range.is_empty(),
                                        )
                                        .clicked()
                                        {
                                            close_docs = Some(range);
                                            ui.close();
                                        }
                                    }
                                });
                            if close_resp.clicked() || whole_tab.middle_clicked() {
                                close_docs = Some(i..i + 1);
                            } else if tab_resp.clicked() {
                                switch_to = Some(i);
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

        if let Some(range) = close_docs {
            self.request_close_docs(range);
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

    fn active_tab(output: &egui::FullOutput, app: &LiltMdApp) -> (Rect, Rect) {
        let fill = |color| {
            output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill == color => Some(r.rect.intersect(s.clip_rect)),
                    _ => None,
                })
                .unwrap()
        };
        (
            fill(app.theme.palette.accent_soft),
            fill(app.theme.palette.accent),
        )
    }

    #[test]
    fn active_file_tab_has_full_width_underline_flush_with_one_divider() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.docs.push(OpenDoc::new_untitled(""));
        let mut output = ctx.run_ui(Default::default(), |ui| app.show_top_bar(ui));
        output.textures_delta.clear();
        let (tab, underline) = active_tab(&output, &app);
        let dividers: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke }
                    if points[0].y < app.theme.tab_height() =>
                {
                    Some((points[0].y - stroke.width / 2., stroke.width))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            dividers,
            [(underline.bottom(), 1.)],
            "tab {tab:?}, underline {underline:?}"
        );
        assert_eq!(underline.x_range(), tab.x_range());
        assert_eq!(underline.bottom(), tab.bottom());
        assert_eq!(underline.height(), 2.);
    }

    #[test]
    fn preview_tab_matches_file_tab_padding_and_full_width_underline() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.apply_preset("Reading");
        app.docs.push(OpenDoc::new_untitled(""));
        let mut files = ctx.run_ui(Default::default(), |ui| app.show_top_bar(ui));
        files.textures_delta.clear();
        let mut preview = ctx.run_ui(Default::default(), |ui| app.show_central(ui));
        preview.textures_delta.clear();
        let (file, file_line) = active_tab(&files, &app);
        let (pane, pane_line) = active_tab(&preview, &app);
        assert_eq!(
            pane_line.x_range(),
            pane.x_range(),
            "tab {pane:?}, underline {pane_line:?}"
        );
        assert_eq!(pane.top().round(), file.top().round());
        assert_eq!(pane_line.y_range(), file_line.y_range());
    }

    #[test]
    fn tab_menu_targets_the_clicked_file_without_switching_to_it() {
        use egui::PointerButton::{Primary, Secondary};
        for (target, command, remaining) in [
            ("B", "Close tab", "AC"),
            ("B", "Close tabs to the left", "BC"),
            ("B", "Close tabs to the right", "AB"),
            ("B", "Close all tabs", ""),
            ("A", "Close tabs to the left", "ABC"),
            ("C", "Close tabs to the right", "ABC"),
        ] {
            let ctx = egui::Context::default();
            let dir = tempfile::tempdir().unwrap();
            let mut app = crate::app::screenshot_app(&ctx, dir.path());
            for title in ["A", "B", "C"] {
                let mut doc = OpenDoc::new_untitled("");
                doc.title = title.into();
                app.docs.push(doc);
            }
            let frame = |app: &mut LiltMdApp, events| {
                let mut output = ctx.run_ui(
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        app.show_top_bar(ui);
                    },
                );
                output.textures_delta.clear();
                output
            };
            let click = |app: &mut LiltMdApp, label: &str, button| {
                let out = frame(app, vec![]);
                let pos = crate::app::painted_text(&out)
                    .find(|t| t.galley.text() == label)
                    .unwrap_or_else(|| panic!("missing {label}"))
                    .visual_bounding_rect()
                    .center();
                for pressed in [true, false] {
                    frame(
                        app,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            },
                        ],
                    );
                }
            };
            frame(&mut app, vec![]);
            click(&mut app, target, Secondary);
            assert_eq!(app.active, 0);
            click(&mut app, command, Primary);
            let titles: String = app.docs.iter().map(|doc| doc.title.as_str()).collect();
            assert_eq!(titles, remaining, "{command} on {target}");
        }
    }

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
    fn overflowing_tabs_and_new_document_stay_above_the_menu_and_global_controls() {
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
            let file = bounds("File");
            assert!(title.bottom() < file.top());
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
                    rect.left() >= right && rect.right() <= width && rect.top() > title.bottom(),
                    "{label} at {rect:?}"
                );
                right = rect.right();
            }
        }
    }

    #[test]
    fn welcome_without_documents_keeps_the_menu_row_only() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(680.0);
            app.show_top_bar(ui);
        });
        output.textures_delta.clear();
        let labels: Vec<_> = crate::app::painted_text(&output)
            .map(|t| t.galley.text().to_owned())
            .collect();
        assert!(labels.iter().any(|label| label == "File"));
        assert!(!labels.iter().any(|label| label == ic::PLUS));
        assert!(!labels.iter().any(|label| label == "Untitled"));
    }
}
