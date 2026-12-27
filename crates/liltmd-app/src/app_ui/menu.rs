use super::*;

impl LiltMdApp {
    pub(super) fn menu_popup_frame(&self) -> egui::Frame {
        let p = self.theme.palette;
        egui::Frame::new()
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(self.theme.radius(self.theme.metrics.radius_md))
            .inner_margin(egui::Margin::same(5))
            .shadow(egui::Shadow {
                offset: [0, 6],
                blur: 18,
                spread: 0,
                color: p.shadow,
            })
    }

    pub fn show_app_menu(&mut self, ui: &mut Ui) {
        let u = self.theme.unit();
        let width = 280.0 * u;
        let max_h = (ui.ctx().content_rect().height() - self.theme.tab_height() - 16.0).max(180.0);
        ui.set_width(width);
        ui.set_max_height(max_h);
        egui::ScrollArea::vertical()
            .id_salt("app-menu-scroll")
            .max_width(width)
            .max_height(max_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                self.show_app_menu_body(ui);
            });
    }

    pub(super) fn scroll_menu<R>(
        ui: &mut Ui,
        id: &str,
        width: f32,
        add: impl FnOnce(&mut Ui) -> R,
    ) -> R {
        let max_h = (ui.ctx().content_rect().height() - 48.0).max(160.0);
        ui.set_width(width);
        ui.set_max_height(max_h);
        egui::ScrollArea::vertical()
            .id_salt(id)
            .max_width(width)
            .max_height(max_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                add(ui)
            })
            .inner
    }

    fn show_app_menu_body(&mut self, ui: &mut Ui) {
        use egui_phosphor::regular as ic;
        let theme = self.theme;
        let has_doc = !self.docs.is_empty();
        let (can_undo, can_redo) = self
            .active_doc()
            .filter(|_| self.can_edit())
            .map(|d| (d.doc.can_undo(), d.doc.can_redo()))
            .unwrap_or((false, false));
        ui.spacing_mut().item_spacing.y = 1.0;

        // File
        widgets::section_label(ui, &theme, "File");
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::FILE_PLUS),
            "New document",
            Some("Ctrl+N"),
            true,
        )
        .clicked()
        {
            self.new_document();
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::FOLDER_OPEN),
            "Open file…",
            Some("Ctrl+O"),
            true,
        )
        .clicked()
        {
            self.open_dialog();
            ui.close();
        }
        let recent: Vec<PathBuf> = self.cfg.existing_recent().into_iter().cloned().collect();
        if !recent.is_empty() {
            let resp = widgets::menu_item(
                ui,
                &theme,
                Some(ic::CLOCK_COUNTER_CLOCKWISE),
                "Open recent",
                None,
                true,
            );
            egui::Popup::menu(&resp)
                .frame(self.menu_popup_frame())
                .show(|ui| {
                    let width = 300.0 * theme.unit();
                    Self::scroll_menu(ui, "recent-menu-scroll", width, |ui| {
                        let mut pick: Option<PathBuf> = None;
                        for path in &recent {
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default();
                            if widgets::menu_item(ui, &theme, Some(ic::FILE_MD), &name, None, true)
                                .clicked()
                            {
                                pick = Some(path.clone());
                            }
                        }
                        if let Some(path) = pick {
                            if let Err(err) = self.open_path(&path, true) {
                                self.toast(ToastKind::Error, format!("Could not open: {err}"));
                            }
                            ui.close();
                        }
                    });
                });
        }
        widgets::menu_separator(ui, &theme);
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::FLOPPY_DISK),
            "Save",
            Some("Ctrl+S"),
            has_doc,
        )
        .clicked()
        {
            self.save_active();
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::FLOPPY_DISK),
            "Save as…",
            Some("Ctrl+Shift+S"),
            has_doc,
        )
        .clicked()
        {
            self.save_active_as_dialog();
            ui.close();
        }
        widgets::menu_separator(ui, &theme);
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::X),
            "Close tab",
            Some("Ctrl+W"),
            has_doc,
        )
        .clicked()
        {
            self.close_active_doc();
            ui.close();
        }
        if widgets::menu_item(ui, &theme, Some(ic::SIGN_OUT), "Quit", Some("Ctrl+Q"), true)
            .clicked()
        {
            ui.close();
            self.request_quit(ui.ctx());
        }

        widgets::menu_separator(ui, &theme);
        if self.can_edit() {
            widgets::section_label(ui, &theme, "Edit");
            let undo_label = self
                .active_doc()
                .and_then(|d| d.doc.undo_label().map(|s| format!("Undo {s}")))
                .unwrap_or_else(|| "Undo".into());
            if widgets::menu_item(
                ui,
                &theme,
                Some(ic::ARROW_COUNTER_CLOCKWISE),
                &undo_label,
                Some("Ctrl+Z"),
                can_undo,
            )
            .clicked()
            {
                self.undo();
                ui.close();
            }
            let redo_label = self
                .active_doc()
                .and_then(|d| d.doc.redo_label().map(|s| format!("Redo {s}")))
                .unwrap_or_else(|| "Redo".into());
            if widgets::menu_item(
                ui,
                &theme,
                Some(ic::ARROW_CLOCKWISE),
                &redo_label,
                Some("Ctrl+Y"),
                can_redo,
            )
            .clicked()
            {
                self.redo();
                ui.close();
            }
            widgets::menu_separator(ui, &theme);
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::MAGNIFYING_GLASS),
            "Find…",
            Some("Ctrl+F"),
            has_doc,
        )
        .clicked()
        {
            self.open_find(false);
            ui.close();
        }
        if self.can_edit()
            && widgets::menu_item(
                ui,
                &theme,
                Some(ic::MAGNIFYING_GLASS_PLUS),
                "Find & replace…",
                Some("Ctrl+H"),
                has_doc,
            )
            .clicked()
        {
            self.open_find(true);
            ui.close();
        }

        // View menu
        widgets::menu_separator(ui, &theme);
        widgets::section_label(ui, &theme, "View");
        for (pane, key, label) in [
            (Pane::Source, "Alt+1", Pane::Source.title()),
            (Pane::Visual, "Alt+2", Pane::Visual.title()),
            (Pane::Preview, "Alt+3", Pane::Preview.title()),
            (Pane::Outline, "Alt+4", "Outline"),
            (
                Pane::Find,
                "Alt+5",
                if self.can_edit() {
                    Pane::Find.title()
                } else {
                    "Find"
                },
            ),
        ] {
            let open = workspace::has_pane(&self.dock, pane);
            let icon = match pane {
                Pane::Source => ic::CODE,
                Pane::Visual => ic::PENCIL_SIMPLE,
                Pane::Preview => ic::EYE,
                Pane::Outline => ic::LIST_BULLETS,
                Pane::Find => ic::MAGNIFYING_GLASS,
            };
            let label = if open {
                format!("{label}  ✓")
            } else {
                label.to_string()
            };
            if widgets::menu_item(ui, &theme, Some(icon), &label, Some(key), true).clicked() {
                if open {
                    workspace::close_pane(&mut self.dock, pane);
                    self.sync_active_view();
                } else {
                    self.open_pane(pane);
                }
                ui.close();
            }
        }
        widgets::menu_separator(ui, &theme);
        let toolbar_resp = widgets::menu_item(
            ui,
            &theme,
            Some(ic::SLIDERS_HORIZONTAL),
            "Workspace preset",
            None,
            true,
        );
        egui::Popup::menu(&toolbar_resp)
            .frame(self.menu_popup_frame())
            .show(|ui| {
                let width = 280.0 * theme.unit();
                Self::scroll_menu(ui, "preset-menu-scroll", width, |ui| {
                    let names = self.preset_names();
                    let active = self.cfg.active_preset.clone();
                    for name in names {
                        let desc = workspace::PRESETS
                            .iter()
                            .find(|(n, _)| *n == name)
                            .map(|(_, d)| *d)
                            .unwrap_or("Custom layout");
                        let label = if name == active {
                            format!("{name}  ✓")
                        } else {
                            name.clone()
                        };
                        let resp = widgets::menu_item(ui, &theme, None, &label, None, true);
                        if resp.clicked() {
                            self.apply_preset(&name);
                            ui.close();
                        }
                        resp.on_hover_text(desc);
                    }
                    widgets::menu_separator(ui, &theme);
                    if widgets::menu_item(
                        ui,
                        &theme,
                        Some(ic::PLUS),
                        "Save current layout as preset…",
                        None,
                        true,
                    )
                    .clicked()
                    {
                        self.modal = Some(Modal::SavePreset {
                            name: String::new(),
                        });
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        &theme,
                        Some(ic::ARROW_COUNTER_CLOCKWISE),
                        "Reset to default",
                        None,
                        true,
                    )
                    .clicked()
                    {
                        self.reset_layout();
                        ui.close();
                    }
                });
            });
        let mut sync_label = if self.sync.enabled {
            "Synchronized scrolling  ✓"
        } else {
            "Synchronized scrolling"
        }
        .to_string();
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::ARROWS_DOWN_UP),
            &sync_label,
            None,
            true,
        )
        .clicked()
        {
            self.sync.enabled = !self.sync.enabled;
            sync_label.clear();
            self.toast(
                ToastKind::Info,
                if self.sync.enabled {
                    "Synchronized scrolling on"
                } else {
                    "Synchronized scrolling off"
                },
            );
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::SIDEBAR_SIMPLE),
            "Toggle sidebar",
            Some("Ctrl+\\"),
            true,
        )
        .clicked()
        {
            self.sidebar_visible = !self.sidebar_visible;
            self.cfg_dirty = true;
            ui.close();
        }
        let tb_label = if self.toolbar_visible {
            "Toolbar  ✓"
        } else {
            "Toolbar"
        };
        if widgets::menu_item(ui, &theme, Some(ic::TEXT_AA), tb_label, None, true).clicked() {
            self.toolbar_visible = !self.toolbar_visible;
            self.cfg_dirty = true;
            ui.close();
        }
        let sb_label = if self.status_bar_visible {
            "Status bar  ✓"
        } else {
            "Status bar"
        };
        if widgets::menu_item(ui, &theme, Some(ic::TEXT_COLUMNS), sb_label, None, true).clicked() {
            self.status_bar_visible = !self.status_bar_visible;
            self.cfg_dirty = true;
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::ARROW_SQUARE_OUT),
            "Distraction-free",
            Some("F11"),
            true,
        )
        .clicked()
        {
            self.toggle_focus_mode();
            ui.close();
        }
        widgets::menu_separator(ui, &theme);
        let theme_resp = widgets::menu_item(
            ui,
            &theme,
            Some(ic::PALETTE),
            "Theme",
            Some(self.cfg.theme.label()),
            true,
        );
        egui::Popup::menu(&theme_resp)
            .frame(self.menu_popup_frame())
            .show(|ui| {
                ui.set_width(170.0 * theme.unit());
                for mode in ThemeMode::all() {
                    let label = if mode == self.cfg.theme {
                        format!("{}  ✓", mode.label())
                    } else {
                        mode.label().to_string()
                    };
                    if widgets::menu_item(ui, &theme, None, &label, None, true).clicked() {
                        self.set_theme_mode(mode, ui.ctx());
                        ui.close();
                    }
                }
            });
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::GEAR),
            "Settings…",
            Some("Ctrl+,"),
            true,
        )
        .clicked()
        {
            self.settings_open = true;
            ui.close();
        }

        // Format menu
        widgets::menu_separator(ui, &theme);
        widgets::section_label(ui, &theme, "Format");
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::TEXT_B),
            "Bold",
            Some("Ctrl+B"),
            has_doc,
        )
        .clicked()
        {
            self.format_inline("**");
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::TEXT_ITALIC),
            "Italic",
            Some("Ctrl+I"),
            has_doc,
        )
        .clicked()
        {
            self.format_inline("*");
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::TEXT_STRIKETHROUGH),
            "Strikethrough",
            Some("Ctrl+Shift+X"),
            has_doc,
        )
        .clicked()
        {
            self.format_inline("~~");
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::CODE),
            "Inline code",
            Some("Ctrl+E"),
            has_doc,
        )
        .clicked()
        {
            self.format_inline("`");
            ui.close();
        }
        if widgets::menu_item(ui, &theme, Some(ic::LINK), "Link…", Some("Ctrl+K"), has_doc)
            .clicked()
        {
            self.format_link();
            ui.close();
        }
        widgets::menu_separator(ui, &theme);
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::PARAGRAPH),
            "Paragraph",
            Some("Ctrl+0"),
            has_doc,
        )
        .clicked()
        {
            self.set_active_block_heading(None);
            ui.close();
        }
        for level in 1..=6u8 {
            let icon = match level {
                1 => ic::TEXT_H_ONE,
                2 => ic::TEXT_H_TWO,
                _ => ic::TEXT_H_THREE,
            };
            if widgets::menu_item(
                ui,
                &theme,
                Some(icon),
                &format!("Heading {level}"),
                Some(&format!("Ctrl+{level}")),
                has_doc,
            )
            .clicked()
            {
                self.set_active_block_heading(Some(level));
                ui.close();
            }
        }
        widgets::menu_separator(ui, &theme);
        for (prefix, icon, label) in [
            (
                liltmd_core::BlockPrefix::Bullet,
                ic::LIST_BULLETS,
                "Bullet list",
            ),
            (
                liltmd_core::BlockPrefix::Ordered,
                ic::LIST_NUMBERS,
                "Numbered list",
            ),
            (
                liltmd_core::BlockPrefix::Task,
                ic::CHECK_SQUARE,
                "Task list",
            ),
            (liltmd_core::BlockPrefix::Quote, ic::QUOTES, "Quote"),
        ] {
            if widgets::menu_item(ui, &theme, Some(icon), label, None, has_doc).clicked() {
                crate::commands::toggle_block_prefix(self, prefix);
                ui.close();
            }
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::CODE_BLOCK),
            "Code block",
            None,
            has_doc,
        )
        .clicked()
        {
            crate::commands::insert_snippet(self, "```\n\n```\n");
            ui.close();
        }

        // Insert menu
        widgets::menu_separator(ui, &theme);
        widgets::section_label(ui, &theme, "Insert");
        if widgets::menu_item(ui, &theme, Some(ic::TABLE), "Table", None, has_doc).clicked() {
            crate::commands::insert_snippet(self, &liltmd_core::edit::table_snippet(3));
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::MATH_OPERATIONS),
            "Math block",
            None,
            has_doc,
        )
        .clicked()
        {
            crate::commands::insert_snippet(self, "$$\n\n$$\n");
            ui.close();
        }
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::SHARE_NETWORK),
            "Mermaid diagram",
            None,
            has_doc,
        )
        .clicked()
        {
            crate::commands::insert_snippet(
                self,
                "```mermaid\nflowchart LR\n    A[Idea] --> B[Draft] --> C[Publish]\n```\n",
            );
            ui.close();
        }
        if widgets::menu_item(ui, &theme, Some(ic::IMAGE), "Image…", None, has_doc).clicked() {
            crate::commands::insert_image_dialog(self);
            ui.close();
        }
        if widgets::menu_item(ui, &theme, Some(ic::MINUS), "Divider", None, has_doc).clicked() {
            crate::commands::insert_snippet(self, "---\n");
            ui.close();
        }
        if widgets::menu_item(ui, &theme, Some(ic::QUOTES), "Footnote", None, has_doc).clicked() {
            crate::commands::insert_footnote(self);
            ui.close();
        }

        // Help
        widgets::menu_separator(ui, &theme);
        if widgets::menu_item(
            ui,
            &theme,
            Some(ic::KEYBOARD),
            "Keyboard shortcuts",
            Some("F1"),
            true,
        )
        .clicked()
        {
            self.shortcuts_open = true;
            ui.close();
        }
        if widgets::menu_item(ui, &theme, Some(ic::INFO), "About LiltMD", None, true).clicked() {
            self.about_open = true;
            ui.close();
        }
    }
}
