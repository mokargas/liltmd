use super::*;

impl LiltMdApp {
    pub fn show_sidebar_panel(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, p.bg_panel);
        ui.painter().line_segment(
            [
                Pos2::new(rect.right() - 0.5, rect.top()),
                Pos2::new(rect.right() - 0.5, rect.bottom()),
            ],
            Stroke::new(1.0, p.border_subtle),
        );
        ui.vertical(|ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                let options = ["Outline", "Find"];
                let selected = match self.sidebar_tab {
                    SidebarTab::Outline => 0,
                    SidebarTab::Find => 1,
                };
                if let Some(idx) = widgets::segmented(ui, &self.theme, &options, selected) {
                    self.sidebar_tab = if idx == 0 {
                        SidebarTab::Outline
                    } else {
                        SidebarTab::Find
                    };
                    self.cfg_dirty = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(6.0);
                    if widgets::icon_button_sized(
                        ui,
                        &self.theme,
                        egui_phosphor::regular::X,
                        "Hide sidebar",
                        false,
                        22.0,
                        12.0,
                    )
                    .clicked()
                    {
                        self.sidebar_visible = false;
                        self.cfg_dirty = true;
                    }
                });
            });
            ui.add_space(8.0);
            match self.sidebar_tab {
                SidebarTab::Outline => {
                    if self.docs.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Open a document to see its outline.")
                                    .font(FontId::new(fonts::fs(12.0), fonts::ui()))
                                    .color(p.text_tertiary),
                            );
                        });
                    } else if let Some(byte) =
                        views::outline::show(ui, &self.theme, &self.docs[self.active], &self.sync)
                    {
                        self.sync.navigate_to(byte);
                        if let Some(doc) = self.docs.get_mut(self.active) {
                            doc.source.scroll_to_byte = Some(byte);
                            doc.source.cursor = byte;
                        }
                    }
                }
                SidebarTab::Find => {
                    if self.docs.is_empty() {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("Open a document to search it.")
                                    .font(FontId::new(fonts::fs(12.0), fonts::ui()))
                                    .color(p.text_tertiary),
                            );
                        });
                    } else {
                        ScrollArea::vertical()
                            .id_salt("sidebar-find-scroll")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add_space(12.0);
                                    ui.vertical(|ui| {
                                        ui.set_width((ui.available_width() - 12.0).max(150.0));
                                        self.find_replace_controls(ui);
                                    });
                                });
                            });
                    }
                }
            }
        });
    }

    pub fn find_replace_controls(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        let theme = self.theme;
        self.refresh_search();
        let width = ui.available_width();

        // Find row
        let focus_find = std::mem::take(&mut self.search.focus_requested);
        let find_resp = widgets::input_field(
            ui,
            &theme,
            Id::new("liltmd-find-input"),
            &mut self.search.query,
            "Find in document",
            width,
            focus_find,
        );
        if find_resp.changed() {
            self.search.dirty = true;
            self.search.active = 0;
            self.refresh_search();
        }
        if find_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.search_step(true);
            self.search.focus_requested = true;
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            // Match count / status
            let status = if let Some(err) = &self.search.error {
                err.clone()
            } else if self.search.query.is_empty() {
                "Type to search".to_string()
            } else if self.search.matches.is_empty() {
                "No results".to_string()
            } else {
                format!(
                    "{} of {}",
                    self.search.active + 1,
                    self.search.matches.len()
                )
            };
            let color = if self.search.error.is_some() {
                p.danger
            } else {
                p.text_tertiary
            };
            ui.label(
                RichText::new(status)
                    .font(FontId::new(fonts::fs(11.5), fonts::ui()))
                    .color(color),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!self.search.matches.is_empty(), |ui| {
                    if widgets::icon_button_sized(
                        ui,
                        &theme,
                        egui_phosphor::regular::ARROW_DOWN,
                        "Next match (Enter)",
                        false,
                        24.0,
                        13.0,
                    )
                    .clicked()
                    {
                        self.search_step(true);
                    }
                    if widgets::icon_button_sized(
                        ui,
                        &theme,
                        egui_phosphor::regular::ARROW_UP,
                        "Previous match (Shift+Enter)",
                        false,
                        24.0,
                        13.0,
                    )
                    .clicked()
                    {
                        self.search_step(false);
                    }
                });
            });
        });

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::chip(ui, &theme, "Aa", self.search.case_sensitive, None)
                .on_hover_text("Match case")
                .clicked()
            {
                self.search.case_sensitive = !self.search.case_sensitive;
                self.search.dirty = true;
                self.refresh_search();
            }
            if widgets::chip(ui, &theme, "Word", self.search.whole_word, None)
                .on_hover_text("Whole word")
                .clicked()
            {
                self.search.whole_word = !self.search.whole_word;
                self.search.dirty = true;
                self.refresh_search();
            }
            if widgets::chip(ui, &theme, ".*", self.search.regex, None)
                .on_hover_text("Regular expression")
                .clicked()
            {
                self.search.regex = !self.search.regex;
                self.search.dirty = true;
                self.refresh_search();
            }
        });

        if self.search.show_replace && self.can_edit() {
            ui.add_space(10.0);
            let replace_resp = widgets::input_field(
                ui,
                &theme,
                Id::new("liltmd-replace-input"),
                &mut self.search.replacement,
                "Replace with…",
                width,
                false,
            );
            if replace_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                self.replace_current();
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_enabled_ui(!self.search.matches.is_empty(), |ui| {
                    if widgets::button(ui, &theme, "Replace", None, ButtonKind::Secondary).clicked()
                    {
                        self.replace_current();
                    }
                    if widgets::button(ui, &theme, "Replace all", None, ButtonKind::Secondary)
                        .clicked()
                    {
                        self.replace_all();
                    }
                });
            });
        }
        if let Some(err) = &self.search.error {
            ui.add_space(6.0);
            ui.label(
                RichText::new(err)
                    .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                    .color(p.danger),
            );
        }
    }
}
