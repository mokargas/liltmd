//! Top-level UI composition for [`SeemdApp`]: tab strip, menus, toolbar,
//! sidebar, dock area, banners, status bar, modals, toasts and automation.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, Ui, Vec2,
};
use egui_dock::{DockArea, DockState};
use seemd_core::files::RecoverySnapshot;

use crate::app::{Modal, SeemdApp, SidebarTab, ToastKind};
use crate::doc::{now_ms, ExternalState, OpenDoc};
use crate::fonts;
use crate::theme::ThemeMode;
use crate::views;
use crate::widgets::{self, ButtonKind};
use crate::workspace::{self, Pane};

impl eframe::App for SeemdApp {
    /// Scripted pointer clicks are delivered as raw input events so egui's
    /// interaction state (hover, press origin, click detection) processes them
    /// exactly like real mouse input. Events pushed mid-frame through
    /// `Context::input_mut` arrive after pointer state is updated and never
    /// register as clicks.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let Some(auto) = &mut self.automation else {
            return;
        };
        if let Some((x, y)) = auto.click_release_pending.take() {
            let pos = egui::pos2(x, y);
            raw_input.events.push(egui::Event::PointerMoved(pos));
            raw_input.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            auto.clicks_frame = auto.frame + 3;
            return;
        }
        if auto.clicks_next < auto.clicks.len() && auto.frame >= auto.clicks_frame {
            let (x, y) = auto.clicks[auto.clicks_next];
            auto.clicks_next += 1;
            let pos = egui::pos2(x, y);
            raw_input.events.push(egui::Event::PointerMoved(pos));
            raw_input.events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            auto.click_release_pending = Some((x, y));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let frame_start = Instant::now();
        let ctx = ui.ctx().clone();
        self.frame_count += 1;
        if self
            .automation
            .as_ref()
            .map(|a| a.first_frame_ms.is_none())
            .unwrap_or(false)
        {
            if let Some(a) = &mut self.automation {
                a.first_frame_ms = Some(a.started.elapsed().as_secs_f32() * 1000.0);
            }
        }

        self.refresh_theme(&ctx);
        self.poll_background(&ctx);
        self.setup_automation_state(&ctx);
        self.inject_automation_input(&ctx);
        self.handle_shortcuts(&ctx);

        // Drag and drop files onto the window.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| {
                    let p = f.path();
                    if p.as_os_str().is_empty() {
                        None
                    } else {
                        Some(p.to_path_buf())
                    }
                })
                .collect()
        });
        for path in dropped {
            if path.is_dir() {
                continue;
            }
            if let Err(err) = self.open_path(&path, true) {
                self.toast(
                    ToastKind::Error,
                    format!("Could not open {}: {err}", path.display()),
                );
            }
        }

        // Window close request: protect unsaved work.
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if self.docs.iter().any(|d| d.is_dirty()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.modal = Some(Modal::ConfirmQuit);
            } else {
                self.save_config(&ctx);
            }
        }

        if self.focus_mode {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(self.theme.palette.bg_editor))
                .show(ui, |ui| {
                    if self.docs.is_empty() {
                        self.show_welcome(ui);
                    } else {
                        self.show_focus_mode(ui);
                    }
                });
        } else {
            egui::Panel::top("seemd-tabbar")
                .exact_size(self.theme.tab_height())
                .frame(
                    egui::Frame::new()
                        .fill(self.theme.palette.bg_panel)
                        .inner_margin(0),
                )
                .show(ui, |ui| self.show_top_bar(ui));
            if self.toolbar_visible && !self.cfg.toolbar_bottom {
                egui::Panel::top("seemd-toolbar")
                    .exact_size(self.theme.toolbar_height())
                    .frame(
                        egui::Frame::new()
                            .fill(self.theme.palette.bg_panel)
                            .inner_margin(0),
                    )
                    .show(ui, |ui| self.show_toolbar(ui));
            }
            if self.status_bar_visible {
                egui::Panel::bottom("seemd-status")
                    .exact_size(self.theme.status_height())
                    .frame(
                        egui::Frame::new()
                            .fill(self.theme.palette.bg_panel)
                            .inner_margin(0),
                    )
                    .show(ui, |ui| self.show_status_bar(ui));
            }
            if self.toolbar_visible && self.cfg.toolbar_bottom {
                egui::Panel::bottom("seemd-toolbar-bottom")
                    .exact_size(self.theme.toolbar_height())
                    .frame(
                        egui::Frame::new()
                            .fill(self.theme.palette.bg_panel)
                            .inner_margin(0),
                    )
                    .show(ui, |ui| self.show_toolbar(ui));
            }
            if self.sidebar_visible {
                egui::Panel::left("seemd-sidebar")
                    .resizable(true)
                    .default_size(240.0)
                    .size_range(190.0..=440.0)
                    .frame(
                        egui::Frame::new()
                            .fill(self.theme.palette.bg_panel)
                            .inner_margin(0),
                    )
                    .show(ui, |ui| self.show_sidebar_panel(ui));
            }
            egui::CentralPanel::default()
                .frame(
                    egui::Frame::new()
                        .fill(self.theme.palette.bg_editor)
                        .inner_margin(0),
                )
                .show(ui, |ui| self.show_central(ui));
        }

        // Floating windows and overlays.
        self.show_settings_window(&ctx);
        self.show_shortcuts_window(&ctx);
        self.show_about_window(&ctx);
        self.show_modals(&ctx);
        self.show_toasts(&ctx);
        self.handle_automation(&ctx);

        let elapsed = frame_start.elapsed().as_secs_f32() * 1000.0;
        self.last_frame_ms = elapsed;
        self.recent_frame_ms.push_back(elapsed);
        while self.recent_frame_ms.len() > 240 {
            self.recent_frame_ms.pop_front();
        }
        if let Some(a) = &mut self.automation {
            a.frame_times_ms.push(elapsed);
        }
    }
}

impl SeemdApp {
    // ------------------------------------------------------------------
    // Top bar with document tabs and the application menu
    // ------------------------------------------------------------------

    pub fn show_top_bar(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, p.bg_panel);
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
            let menu_resp = widgets::icon_button(
                ui,
                &self.theme,
                egui_phosphor::regular::HAMBURGER,
                "Menu",
                false,
            );
            egui::Popup::menu(&menu_resp)
                .frame(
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
                        }),
                )
                .gap(4.0)
                .show(|ui| self.show_app_menu(ui));

            ui.add_space(4.0);

            // Document tabs.
            let tabs_id = Id::new("seemd-doc-tabs");
            ScrollArea::horizontal()
                .id_salt(tabs_id)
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

            // Right-aligned global controls.
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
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
                    "Find & replace (Ctrl+F)",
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

        if let Some(i) = close_doc {
            self.request_close_doc(i);
        } else if let Some(i) = switch_to {
            self.switch_doc(i);
        }
    }

    fn menu_popup_frame(&self) -> egui::Frame {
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

    fn show_app_menu(&mut self, ui: &mut Ui) {
        use egui_phosphor::regular as ic;
        let theme = self.theme;
        let has_doc = !self.docs.is_empty();
        let (can_undo, can_redo) = self
            .active_doc()
            .map(|d| (d.doc.can_undo(), d.doc.can_redo()))
            .unwrap_or((false, false));
        ui.set_min_width(250.0);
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
                    ui.set_min_width(280.0);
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
        if widgets::menu_item(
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
            (Pane::Source, "Alt+1", "Source"),
            (Pane::Visual, "Alt+2", "Visual"),
            (Pane::Preview, "Alt+3", "Preview"),
            (Pane::Outline, "Alt+4", "Outline"),
            (Pane::Find, "Alt+5", "Find & Replace"),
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
                } else {
                    workspace::open_pane(&mut self.dock, pane);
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
                ui.set_min_width(240.0);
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
                ui.set_min_width(150.0);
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
                seemd_core::BlockPrefix::Bullet,
                ic::LIST_BULLETS,
                "Bullet list",
            ),
            (
                seemd_core::BlockPrefix::Ordered,
                ic::LIST_NUMBERS,
                "Numbered list",
            ),
            (seemd_core::BlockPrefix::Task, ic::CHECK_SQUARE, "Task list"),
            (seemd_core::BlockPrefix::Quote, ic::QUOTES, "Quote"),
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
            crate::commands::insert_snippet(self, &seemd_core::edit::table_snippet(3));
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
        if widgets::menu_item(ui, &theme, Some(ic::INFO), "About Seemd", None, true).clicked() {
            self.about_open = true;
            ui.close();
        }
    }

    // ------------------------------------------------------------------
    // Toolbar
    // ------------------------------------------------------------------

    pub fn show_toolbar(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, p.bg_panel);
        if self.cfg.toolbar_bottom {
            ui.painter().line_segment(
                [
                    Pos2::new(rect.left(), rect.top() + 0.5),
                    Pos2::new(rect.right(), rect.top() + 0.5),
                ],
                Stroke::new(1.0, p.border_subtle),
            );
        } else {
            ui.painter().line_segment(
                [
                    Pos2::new(rect.left(), rect.bottom() - 0.5),
                    Pos2::new(rect.right(), rect.bottom() - 0.5),
                ],
                Stroke::new(1.0, p.border_subtle),
            );
        }
        let has_doc = !self.docs.is_empty();
        let groups = self.cfg.toolbar_groups.clone();
        let theme = self.theme;

        let u = self.theme.unit();
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0 * u;
            ui.add_space(12.0 * u);
            let mut first = true;
            let sep = |ui: &mut Ui, first: &mut bool| {
                if !*first {
                    widgets::v_separator(ui, &theme);
                }
                *first = false;
            };

            if groups.file {
                sep(ui, &mut first);
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::FILE_PLUS,
                    None,
                    "New document (Ctrl+N)",
                    false,
                )
                .clicked()
                {
                    self.new_document();
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::FOLDER_OPEN,
                    None,
                    "Open file (Ctrl+O)",
                    false,
                )
                .clicked()
                {
                    self.open_dialog();
                }
                ui.add_enabled_ui(has_doc, |ui| {
                    if widgets::toolbar_button(
                        ui,
                        &theme,
                        egui_phosphor::regular::FLOPPY_DISK,
                        None,
                        "Save (Ctrl+S)",
                        false,
                    )
                    .clicked()
                    {
                        self.save_active();
                    }
                });
            }
            if groups.edit && has_doc {
                sep(ui, &mut first);
                let (can_undo, can_redo, undo_tip, redo_tip) = self
                    .active_doc()
                    .map(|d| {
                        (
                            d.doc.can_undo(),
                            d.doc.can_redo(),
                            d.doc
                                .undo_label()
                                .map(|l| format!("Undo {l} (Ctrl+Z)"))
                                .unwrap_or_else(|| "Undo (Ctrl+Z)".into()),
                            d.doc
                                .redo_label()
                                .map(|l| format!("Redo {l} (Ctrl+Y)"))
                                .unwrap_or_else(|| "Redo (Ctrl+Y)".into()),
                        )
                    })
                    .unwrap_or((false, false, String::new(), String::new()));
                ui.add_enabled_ui(can_undo, |ui| {
                    if widgets::toolbar_button(
                        ui,
                        &theme,
                        egui_phosphor::regular::ARROW_COUNTER_CLOCKWISE,
                        None,
                        &undo_tip,
                        false,
                    )
                    .clicked()
                    {
                        self.undo();
                    }
                });
                ui.add_enabled_ui(can_redo, |ui| {
                    if widgets::toolbar_button(
                        ui,
                        &theme,
                        egui_phosphor::regular::ARROW_CLOCKWISE,
                        None,
                        &redo_tip,
                        false,
                    )
                    .clicked()
                    {
                        self.redo();
                    }
                });
            }
            if groups.format && has_doc {
                sep(ui, &mut first);
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::TEXT_B,
                    None,
                    "Bold (Ctrl+B)",
                    false,
                )
                .clicked()
                {
                    self.format_inline("**");
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::TEXT_ITALIC,
                    None,
                    "Italic (Ctrl+I)",
                    false,
                )
                .clicked()
                {
                    self.format_inline("*");
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::TEXT_STRIKETHROUGH,
                    None,
                    "Strikethrough (Ctrl+Shift+X)",
                    false,
                )
                .clicked()
                {
                    self.format_inline("~~");
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::CODE,
                    None,
                    "Inline code (Ctrl+E)",
                    false,
                )
                .clicked()
                {
                    self.format_inline("`");
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::LINK,
                    None,
                    "Link (Ctrl+K)",
                    false,
                )
                .clicked()
                {
                    self.format_link();
                }
            }
            if groups.block && has_doc {
                sep(ui, &mut first);
                // Heading selector
                let current_label = self
                    .active_doc()
                    .map(crate::commands::current_block_label)
                    .unwrap_or_else(|| "Paragraph".into());
                let resp = widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::PARAGRAPH,
                    Some(&current_label),
                    "Turn block into…",
                    false,
                );
                egui::Popup::menu(&resp)
                    .frame(self.menu_popup_frame())
                    .show(|ui| {
                        ui.set_min_width(180.0);
                        if widgets::menu_item(
                            ui,
                            &theme,
                            Some(egui_phosphor::regular::PARAGRAPH),
                            "Paragraph",
                            Some("Ctrl+0"),
                            true,
                        )
                        .clicked()
                        {
                            self.set_active_block_heading(None);
                            ui.close();
                        }
                        for level in 1..=6u8 {
                            if widgets::menu_item(
                                ui,
                                &theme,
                                None,
                                &format!("Heading {level}"),
                                Some(&format!("Ctrl+{level}")),
                                true,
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
                                seemd_core::BlockPrefix::Bullet,
                                egui_phosphor::regular::LIST_BULLETS,
                                "Bullet list",
                            ),
                            (
                                seemd_core::BlockPrefix::Ordered,
                                egui_phosphor::regular::LIST_NUMBERS,
                                "Numbered list",
                            ),
                            (
                                seemd_core::BlockPrefix::Task,
                                egui_phosphor::regular::CHECK_SQUARE,
                                "Task list",
                            ),
                            (
                                seemd_core::BlockPrefix::Quote,
                                egui_phosphor::regular::QUOTES,
                                "Quote",
                            ),
                        ] {
                            if widgets::menu_item(ui, &theme, Some(icon), label, None, true)
                                .clicked()
                            {
                                crate::commands::toggle_block_prefix(self, prefix);
                                ui.close();
                            }
                        }
                    });
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::LIST_BULLETS,
                    None,
                    "Bullet list",
                    false,
                )
                .clicked()
                {
                    crate::commands::toggle_block_prefix(self, seemd_core::BlockPrefix::Bullet);
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::LIST_NUMBERS,
                    None,
                    "Numbered list",
                    false,
                )
                .clicked()
                {
                    crate::commands::toggle_block_prefix(self, seemd_core::BlockPrefix::Ordered);
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::CHECK_SQUARE,
                    None,
                    "Task list",
                    false,
                )
                .clicked()
                {
                    crate::commands::toggle_block_prefix(self, seemd_core::BlockPrefix::Task);
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::QUOTES,
                    None,
                    "Quote",
                    false,
                )
                .clicked()
                {
                    crate::commands::toggle_block_prefix(self, seemd_core::BlockPrefix::Quote);
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::CODE_BLOCK,
                    None,
                    "Code block",
                    false,
                )
                .clicked()
                {
                    crate::commands::insert_snippet(self, "```\n\n```\n");
                }
            }
            if groups.insert && has_doc {
                sep(ui, &mut first);
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::TABLE,
                    None,
                    "Insert table",
                    false,
                )
                .clicked()
                {
                    crate::commands::insert_snippet(self, &seemd_core::edit::table_snippet(3));
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::IMAGE,
                    None,
                    "Insert image",
                    false,
                )
                .clicked()
                {
                    crate::commands::insert_image_dialog(self);
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::MATH_OPERATIONS,
                    None,
                    "Math block",
                    false,
                )
                .clicked()
                {
                    crate::commands::insert_snippet(self, "$$\n\n$$\n");
                }
                if widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::SHARE_NETWORK,
                    None,
                    "Mermaid diagram",
                    false,
                )
                .clicked()
                {
                    crate::commands::insert_snippet(
                        self,
                        "```mermaid\nflowchart LR\n    A[Idea] --> B[Draft] --> C[Publish]\n```\n",
                    );
                }
            }

            if groups.workspace {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0 * u);
                    let active = self.cfg.active_preset.clone();
                    let resp = widgets::toolbar_button(
                        ui,
                        &theme,
                        egui_phosphor::regular::SQUARES_FOUR,
                        Some(&active),
                        "Workspace layout",
                        false,
                    );
                    egui::Popup::menu(&resp)
                        .frame(self.menu_popup_frame())
                        .show(|ui| {
                            ui.set_min_width(250.0);
                            let names = self.preset_names();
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
                                let r = widgets::menu_item(ui, &theme, None, &label, None, true);
                                if r.clicked() {
                                    self.apply_preset(&name);
                                    ui.close();
                                }
                                r.on_hover_text(desc);
                            }
                            widgets::menu_separator(ui, &theme);
                            if widgets::menu_item(
                                ui,
                                &theme,
                                Some(egui_phosphor::regular::PLUS),
                                "Save layout as preset…",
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
                                Some(egui_phosphor::regular::ARROW_COUNTER_CLOCKWISE),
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
                    let sync_active = self.sync.enabled;
                    if widgets::toolbar_button(
                        ui,
                        &theme,
                        egui_phosphor::regular::ARROWS_DOWN_UP,
                        None,
                        "Synchronized scrolling",
                        sync_active,
                    )
                    .clicked()
                    {
                        self.sync.enabled = !self.sync.enabled;
                    }
                    if widgets::toolbar_button(
                        ui,
                        &theme,
                        egui_phosphor::regular::SIDEBAR_SIMPLE,
                        None,
                        "Toggle sidebar (Ctrl+\\)",
                        self.sidebar_visible,
                    )
                    .clicked()
                    {
                        self.sidebar_visible = !self.sidebar_visible;
                        self.cfg_dirty = true;
                    }
                });
            }
        });
    }

    // ------------------------------------------------------------------
    // Sidebar
    // ------------------------------------------------------------------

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
            Id::new("seemd-find-input"),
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

        if self.search.show_replace {
            ui.add_space(10.0);
            let replace_resp = widgets::input_field(
                ui,
                &theme,
                Id::new("seemd-replace-input"),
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

    // ------------------------------------------------------------------
    // Central area
    // ------------------------------------------------------------------

    pub fn show_central(&mut self, ui: &mut Ui) {
        if self.docs.is_empty() {
            self.show_welcome(ui);
            return;
        }
        self.show_doc_banners(ui);
        if self.focus_mode {
            self.show_focus_mode(ui);
            return;
        }
        let mut dock = std::mem::replace(&mut self.dock, DockState::new(vec![]));
        let style = workspace::dock_style(&self.theme);
        let mut viewer = crate::app::Viewer { app: self };
        DockArea::new(&mut dock)
            .id(Id::new("seemd-dock"))
            .style(style)
            .show_close_buttons(true)
            .show_add_buttons(false)
            .show_add_popup(false)
            .show_leaf_close_all_buttons(false)
            .show_leaf_collapse_buttons(false)
            .show_window_close_buttons(true)
            .show_window_collapse_buttons(false)
            .draggable_tabs(true)
            .show_inside(ui, &mut viewer);
        self.dock = dock;
    }

    pub fn show_focus_mode(&mut self, ui: &mut Ui) {
        let p = self.theme.palette;
        // Floating exit hint.
        egui::Area::new(Id::new("focus-exit"))
            .anchor(Align2::RIGHT_TOP, [-16.0, 14.0])
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(widgets::with_alpha(p.bg_elevated, 0xE6))
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .corner_radius(self.theme.radius(16))
                    .inner_margin(egui::Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new("Distraction-free")
                                    .font(FontId::new(fonts::fs(11.5), fonts::ui_medium()))
                                    .color(p.text_secondary),
                            );
                            widgets::kbd(ui, &self.theme, "Esc");
                        });
                    });
            });
        let pane = workspace::open_document_views(&self.dock)
            .into_iter()
            .next()
            .unwrap_or(Pane::Visual);
        let pane = match pane {
            Pane::Visual | Pane::Preview | Pane::Source => pane,
            _ => Pane::Visual,
        };
        self.show_pane(ui, pane);
    }

    /// Render external-change banners. Returns true if a banner was shown.
    pub fn show_doc_banners(&mut self, ui: &mut Ui) -> bool {
        let Some(doc) = self.docs.get(self.active) else {
            return false;
        };
        let external = doc.external.clone();
        let p = self.theme.palette;
        enum BannerAction {
            Reload,
            Dismiss,
            SaveAs,
        }
        let (bg, _border, icon, color, title, body, actions): (Color32, Color32, &str, Color32, String, String, Vec<(&str, BannerAction)>) = match external {
            ExternalState::Synced => return false,
            ExternalState::ChangedOnDisk { .. } => (
                p.warning_soft,
                p.warning,
                egui_phosphor::regular::CLOUD_ARROW_DOWN,
                p.warning,
                "This file changed on disk".to_string(),
                "Reload it to see the latest version. Your editor has no unsaved changes.".to_string(),
                vec![("Reload", BannerAction::Reload), ("Dismiss", BannerAction::Dismiss)],
            ),
            ExternalState::Conflict { .. } => (
                p.danger_soft,
                p.danger,
                egui_phosphor::regular::WARNING,
                p.danger,
                "This file changed on disk while you were editing".to_string(),
                "Reloading replaces your unsaved edits. Save a copy first if you want to keep both.".to_string(),
                vec![("Reload, discard mine", BannerAction::Reload), ("Save a copy…", BannerAction::SaveAs), ("Keep mine", BannerAction::Dismiss)],
            ),
            ExternalState::MissingOnDisk => (
                p.warning_soft,
                p.warning,
                egui_phosphor::regular::WARNING,
                p.warning,
                "This file was moved or deleted on disk".to_string(),
                "Your text is still here. Save it to write the file again.".to_string(),
                vec![("Save as…", BannerAction::SaveAs), ("Keep editing", BannerAction::Dismiss)],
            ),
            ExternalState::Notify(msg) => (
                p.accent_soft,
                p.accent,
                egui_phosphor::regular::INFO,
                p.accent_text,
                msg,
                String::new(),
                vec![("Dismiss", BannerAction::Dismiss)],
            ),
        };
        let theme = self.theme;
        let mut chosen: Option<BannerAction> = None;
        egui::Frame::new()
            .fill(bg)
            .inner_margin(egui::Margin::symmetric(14, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new(icon)
                            .font(widgets::phosphor(16.0))
                            .color(color),
                    );
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(title)
                                .font(FontId::new(fonts::fs(12.5), fonts::ui_semibold()))
                                .color(p.text_primary),
                        );
                        if !body.is_empty() {
                            ui.label(
                                RichText::new(body)
                                    .font(FontId::new(fonts::fs(11.5), fonts::ui()))
                                    .color(p.text_secondary),
                            );
                        }
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (label, action) in actions.iter().rev() {
                            if widgets::button(ui, &theme, label, None, ButtonKind::Secondary)
                                .clicked()
                            {
                                chosen = Some(match action {
                                    BannerAction::Reload => BannerAction::Reload,
                                    BannerAction::Dismiss => BannerAction::Dismiss,
                                    BannerAction::SaveAs => BannerAction::SaveAs,
                                });
                            }
                        }
                    });
                });
            });
        let mut border_rect = Rect::ZERO;
        border_rect.set_width(ui.max_rect().width());
        let _ = border_rect;
        match chosen {
            Some(BannerAction::Reload) => self.reload_active(),
            Some(BannerAction::Dismiss) => {
                if let Some(doc) = self.docs.get_mut(self.active) {
                    if let ExternalState::ChangedOnDisk { stamp }
                    | ExternalState::Conflict { stamp } = &doc.external
                    {
                        // Acknowledging a conflict keeps the in-memory version;
                        // record the new disk stamp so we don't re-prompt.
                        doc.doc.disk = Some(stamp.clone());
                    }
                    doc.external = ExternalState::Synced;
                }
            }
            Some(BannerAction::SaveAs) => self.save_active_as_dialog(),
            None => {}
        }
        true
    }

    // ------------------------------------------------------------------
    // Status bar
    // ------------------------------------------------------------------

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
        let pending = doc.parse_pending;

        let u = self.theme.unit();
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
            ui.label(
                RichText::new(&path_label)
                    .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                    .color(p.text_tertiary),
            );
            if pending {
                ui.label(
                    RichText::new("·  Parsing…")
                        .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                        .color(p.warning),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!("{eol}{bom}"))
                        .font(FontId::new(fonts::fs(11.0), fonts::mono()))
                        .color(p.text_tertiary),
                );
                ui.label(RichText::new("·").color(p.text_tertiary));
                ui.label(
                    RichText::new(format!(
                        "{} words  ·  {} lines  ·  {} min read",
                        stats.words, stats.lines, stats.reading_minutes
                    ))
                    .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                    .color(p.text_secondary),
                );
                if let Some(heading) = &heading {
                    ui.label(RichText::new("·").color(p.text_tertiary));
                    ui.label(
                        RichText::new(widgets::truncate(heading, 34))
                            .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                            .color(p.text_secondary),
                    );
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

    // ------------------------------------------------------------------
    // Toasts
    // ------------------------------------------------------------------

    pub fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = now_ms();
        self.toasts
            .retain(|t| now.saturating_sub(t.created_ms) < 3800);
        if self.toasts.is_empty() {
            return;
        }
        let p = self.theme.palette;
        let theme = self.theme;
        let mut dismiss: Option<u64> = None;
        egui::Area::new(Id::new("seemd-toasts"))
            .anchor(Align2::RIGHT_BOTTOM, [-18.0, -40.0])
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(420.0);
                for toast in self.toasts.iter().rev() {
                    let (icon, color) = match toast.kind {
                        ToastKind::Info => (egui_phosphor::regular::INFO, p.text_secondary),
                        ToastKind::Success => (egui_phosphor::regular::CHECK_CIRCLE, p.success),
                        ToastKind::Error => (egui_phosphor::regular::WARNING, p.danger),
                    };
                    egui::Frame::new()
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0, p.border_subtle))
                        .corner_radius(theme.radius(theme.metrics.radius_md))
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .shadow(egui::Shadow {
                            offset: [0, 4],
                            blur: 14,
                            spread: 0,
                            color: p.shadow,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(
                                    RichText::new(icon)
                                        .font(widgets::phosphor(15.0))
                                        .color(color),
                                );
                                ui.label(
                                    RichText::new(&toast.message)
                                        .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                                        .color(p.text_primary),
                                );
                                if widgets::icon_button_sized(
                                    ui,
                                    &theme,
                                    egui_phosphor::regular::X,
                                    "Dismiss",
                                    false,
                                    20.0,
                                    11.0,
                                )
                                .clicked()
                                {
                                    dismiss = Some(toast.id);
                                }
                            });
                        });
                }
            });
        if let Some(id) = dismiss {
            self.toasts.retain(|t| t.id != id);
        }
        ctx.request_repaint_after(Duration::from_millis(200));
    }

    // ------------------------------------------------------------------
    // Modals
    // ------------------------------------------------------------------

    pub fn show_modals(&mut self, ctx: &egui::Context) {
        // Recovery prompt takes priority at startup.
        if !self.recovery_prompts.is_empty() {
            self.show_recovery_modal(ctx);
            return;
        }
        let Some(modal) = self.modal.clone() else {
            return;
        };
        let modal_for_reopen = modal.clone();
        let p = self.theme.palette;
        let theme = self.theme;
        let mut next_modal: Option<Modal> = None;
        let mut keep_open = true;
        match modal {
            Modal::ConfirmCloseDoc { index } => {
                let title = self
                    .docs
                    .get(index)
                    .map(|d| d.title.clone())
                    .unwrap_or_default();
                egui::Modal::new(Id::new("confirm-close")).show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(
                        RichText::new(format!("Save changes to “{title}”?"))
                            .font(FontId::new(fonts::fs(16.0), fonts::ui_semibold()))
                            .color(p.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Your edits will be lost if you close without saving.")
                            .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                            .color(p.text_secondary),
                    );
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &theme, "Save", None, ButtonKind::Primary).clicked()
                        {
                            if let Some(path) =
                                self.docs.get(index).and_then(|d| d.doc.path.clone())
                            {
                                let old_key = self.docs[index].recovery_key.clone();
                                match self.docs[index].save_to(&path, &self.recovery) {
                                    Ok(()) => {
                                        let new_key = seemd_core::files::recovery_key(
                                            Some(&path),
                                            self.docs[index].doc.id,
                                        );
                                        if new_key != old_key {
                                            let _ = self.recovery.remove_snapshot(&old_key);
                                            self.docs[index].recovery_key = new_key;
                                        }
                                        self.cfg.touch_recent(&path);
                                        self.cfg_dirty = true;
                                        keep_open = false;
                                        self.remove_doc(index);
                                    }
                                    Err(err) => {
                                        self.toast(ToastKind::Error, format!("Save failed: {err}"))
                                    }
                                }
                            } else {
                                // Ask for a path; if the user picks one, save and close.
                                let title = self.docs[index].title.clone();
                                let mut dialog = rfd::FileDialog::new()
                                    .add_filter("Markdown", &["md", "markdown", "mdown", "mkd"])
                                    .set_file_name(format!("{title}.md"));
                                if let Some(dir) = &self.cfg.last_dir {
                                    dialog = dialog.set_directory(dir);
                                }
                                if let Some(path) = dialog.save_file() {
                                    let old_key = self.docs[index].recovery_key.clone();
                                    match self.docs[index].save_to(&path, &self.recovery) {
                                        Ok(()) => {
                                            let new_key = seemd_core::files::recovery_key(
                                                Some(&path),
                                                self.docs[index].doc.id,
                                            );
                                            if new_key != old_key {
                                                let _ = self.recovery.remove_snapshot(&old_key);
                                                self.docs[index].recovery_key = new_key;
                                            }
                                            self.cfg.touch_recent(&path);
                                            self.cfg.set_dir(&path);
                                            self.cfg_dirty = true;
                                            keep_open = false;
                                            self.remove_doc(index);
                                        }
                                        Err(err) => self
                                            .toast(ToastKind::Error, format!("Save failed: {err}")),
                                    }
                                }
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, &theme, "Discard", None, ButtonKind::Danger)
                                .clicked()
                            {
                                keep_open = false;
                                self.remove_doc(index);
                            }
                            if widgets::button(ui, &theme, "Cancel", None, ButtonKind::Ghost)
                                .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });
                });
            }
            Modal::ConfirmQuit => {
                let dirty_count = self.docs.iter().filter(|d| d.is_dirty()).count();
                egui::Modal::new(Id::new("confirm-quit")).show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui.label(
                        RichText::new("Save changes before quitting?")
                            .font(FontId::new(fonts::fs(16.0), fonts::ui_semibold()))
                            .color(p.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "{dirty_count} document{} unsaved changes.",
                            if dirty_count == 1 { " has" } else { "s have" }
                        ))
                        .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                        .color(p.text_secondary),
                    );
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &theme, "Save all", None, ButtonKind::Primary)
                            .clicked()
                        {
                            keep_open = false;
                            self.save_all();
                            if !self.docs.iter().any(|d| d.is_dirty()) {
                                self.quit_now(ctx);
                            } else {
                                self.toast(
                                    ToastKind::Info,
                                    "Some documents still have unsaved changes",
                                );
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(
                                ui,
                                &theme,
                                "Discard & quit",
                                None,
                                ButtonKind::Danger,
                            )
                            .clicked()
                            {
                                keep_open = false;
                                self.quit_now(ctx);
                            }
                            if widgets::button(ui, &theme, "Cancel", None, ButtonKind::Ghost)
                                .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });
                });
            }
            Modal::SavePreset { mut name } => {
                egui::Modal::new(Id::new("save-preset")).show(ctx, |ui| {
                    ui.set_width(360.0);
                    ui.label(
                        RichText::new("Save workspace preset")
                            .font(FontId::new(fonts::fs(16.0), fonts::ui_semibold()))
                            .color(p.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(
                            "Store the current pane layout under a name you can recall later.",
                        )
                        .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                        .color(p.text_secondary),
                    );
                    ui.add_space(12.0);
                    let resp = widgets::input_field(
                        ui,
                        &theme,
                        Id::new("preset-name"),
                        &mut name,
                        "e.g. Research",
                        320.0,
                        true,
                    );
                    let submit = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &theme, "Save preset", None, ButtonKind::Primary)
                            .clicked()
                            || submit
                        {
                            if name.trim().is_empty() {
                                next_modal = Some(Modal::SavePreset { name });
                            } else {
                                self.save_current_preset(&name);
                                keep_open = false;
                            }
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, &theme, "Cancel", None, ButtonKind::Ghost)
                                .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });
                });
            }
            Modal::DeletePreset { name } => {
                egui::Modal::new(Id::new("delete-preset")).show(ctx, |ui| {
                    ui.set_width(340.0);
                    ui.label(
                        RichText::new(format!("Delete preset “{name}”?"))
                            .font(FontId::new(fonts::fs(15.0), fonts::ui_semibold()))
                            .color(p.text_primary),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &theme, "Delete", None, ButtonKind::Danger).clicked()
                        {
                            self.delete_preset(&name);
                            keep_open = false;
                        }
                        if widgets::button(ui, &theme, "Cancel", None, ButtonKind::Ghost).clicked()
                        {
                            keep_open = false;
                        }
                    });
                });
            }
            Modal::RenamePreset { from, mut to } => {
                egui::Modal::new(Id::new("rename-preset")).show(ctx, |ui| {
                    ui.set_width(340.0);
                    ui.label(
                        RichText::new(format!("Rename “{from}”"))
                            .font(FontId::new(fonts::fs(15.0), fonts::ui_semibold()))
                            .color(p.text_primary),
                    );
                    ui.add_space(10.0);
                    widgets::input_field(
                        ui,
                        &theme,
                        Id::new("rename-preset-input"),
                        &mut to,
                        "New name",
                        300.0,
                        true,
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &theme, "Rename", None, ButtonKind::Primary)
                            .clicked()
                        {
                            let to_trim = to.trim().to_string();
                            if !to_trim.is_empty() && to_trim != from {
                                if let Some(v) = self.cfg.custom_presets.remove(&from) {
                                    self.cfg.custom_presets.insert(to_trim.clone(), v);
                                    if self.cfg.active_preset == from {
                                        self.cfg.active_preset = to_trim;
                                    }
                                    self.cfg_dirty = true;
                                }
                            }
                            keep_open = false;
                        }
                        if widgets::button(ui, &theme, "Cancel", None, ButtonKind::Ghost).clicked()
                        {
                            keep_open = false;
                        }
                    });
                });
            }
            Modal::UnsavedOpen { path } => {
                egui::Modal::new(Id::new("unsaved-open")).show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.label(
                        RichText::new("You have unsaved changes")
                            .font(FontId::new(fonts::fs(15.0), fonts::ui_semibold()))
                            .color(p.text_primary),
                    );
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        if widgets::button(ui, &theme, "Open file", None, ButtonKind::Primary)
                            .clicked()
                        {
                            if let Err(err) = self.open_path(&path, true) {
                                self.toast(ToastKind::Error, format!("Could not open: {err}"));
                            }
                            keep_open = false;
                        }
                        if widgets::button(ui, &theme, "Cancel", None, ButtonKind::Ghost).clicked()
                        {
                            keep_open = false;
                        }
                    });
                });
            }
        }
        if keep_open {
            self.modal = next_modal.or(Some(modal_for_reopen));
        } else {
            self.modal = next_modal;
        }
    }

    fn show_recovery_modal(&mut self, ctx: &egui::Context) {
        let p = self.theme.palette;
        let theme = self.theme;
        let prompts = self.recovery_prompts.clone();
        let mut restore: Option<RecoverySnapshot> = None;
        let mut discard: Option<String> = None;
        let mut discard_all = false;
        egui::Modal::new(Id::new("recovery-prompt")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(egui_phosphor::regular::CLOCK_COUNTER_CLOCKWISE)
                        .font(widgets::phosphor(20.0))
                        .color(p.accent_text),
                );
                ui.label(
                    RichText::new("Recover unsaved work?")
                        .font(FontId::new(fonts::fs(17.0), fonts::ui_semibold()))
                        .color(p.text_primary),
                );
            });
            ui.add_space(6.0);
            ui.label(
                RichText::new(
                    "Seemd found drafts from your last session that were not saved to disk.",
                )
                .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                .color(p.text_secondary),
            );
            ui.add_space(12.0);
            for snap in &prompts {
                egui::Frame::new()
                    .fill(p.bg_subtle)
                    .corner_radius(theme.radius(6))
                    .inner_margin(egui::Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(&snap.title)
                                        .font(FontId::new(fonts::fs(13.0), fonts::ui_semibold()))
                                        .color(p.text_primary),
                                );
                                let path = snap
                                    .path
                                    .as_ref()
                                    .map(|pp| pp.display().to_string())
                                    .unwrap_or_else(|| "Untitled document".into());
                                ui.label(
                                    RichText::new(widgets::truncate(&path, 56))
                                        .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                        .color(p.text_tertiary),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::button(ui, &theme, "Discard", None, ButtonKind::Ghost)
                                    .clicked()
                                {
                                    discard = Some(snap.key.clone());
                                }
                                if widgets::button(ui, &theme, "Restore", None, ButtonKind::Primary)
                                    .clicked()
                                {
                                    restore = Some(snap.clone());
                                }
                            });
                        });
                    });
                ui.add_space(6.0);
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if widgets::button(ui, &theme, "Discard all", None, ButtonKind::Ghost).clicked() {
                    discard_all = true;
                }
            });
        });
        if discard_all {
            for snap in &prompts {
                self.snapshots.cancel(&snap.key);
                let _ = self.recovery.remove_snapshot(&snap.key);
            }
            self.recovery_prompts.clear();
        } else if let Some(snap) = restore {
            let open = OpenDoc::from_recovery(&snap);
            let _ = self.recovery.remove_snapshot(&snap.key);
            self.docs.push(open);
            self.active = self.docs.len() - 1;
            self.sync.reset(0);
            self.recovery_prompts.retain(|s| s.key != snap.key);
            self.toast(ToastKind::Info, format!("Restored “{}”", snap.title));
        } else if let Some(key) = discard {
            self.snapshots.cancel(&key);
            let _ = self.recovery.remove_snapshot(&key);
            self.recovery_prompts.retain(|s| s.key != key);
        }
    }

    // ------------------------------------------------------------------
    // Automation (screenshots / benchmarks)
    // ------------------------------------------------------------------

    /// Inject scripted text input at the start of a frame so it is processed
    /// by the focused editor exactly like a user keystroke.
    fn inject_automation_input(&mut self, ctx: &egui::Context) {
        let Some(auto) = &mut self.automation else {
            return;
        };
        if let Some(text) = auto.type_text.clone() {
            if !auto.type_done && auto.frame >= auto.type_frame {
                auto.type_done = true;
                ctx.input_mut(|i| {
                    i.events.push(egui::Event::Text(text));
                });
                ctx.request_repaint();
            }
        }
        // Scripted keys: one token per frame, starting at frame 12.
        if auto.keys_next < auto.keys.len() && auto.frame >= auto.keys_frame {
            let token = auto.keys[auto.keys_next].clone();
            auto.keys_next += 1;
            auto.keys_frame += 2;
            inject_key_token(ctx, &token);
            ctx.request_repaint();
        }
    }

    fn setup_automation_state(&mut self, ctx: &egui::Context) {
        let (demo, preset, open) = match &self.automation {
            Some(a) if a.frame == 0 => (a.demo.clone(), a.preset.clone(), a.open.clone()),
            _ => return,
        };
        if let Some(preset) = preset {
            if self.cfg.active_preset != preset {
                self.apply_preset(&preset);
            }
        }
        if let Some(demo) = demo {
            crate::commands::setup_demo(self, &demo, ctx);
        }
        if let Some(path) = open {
            if self.docs.is_empty() {
                let _ = self.open_path(&path, true);
            }
        }
        if self.docs.is_empty() {
            if let Some(a) = &self.automation {
                if a.bench {
                    self.new_document();
                }
            }
        }
    }

    fn handle_automation(&mut self, ctx: &egui::Context) {
        let Some(mut auto) = self.automation.take() else {
            return;
        };
        auto.frame += 1;
        if auto.exit_after {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if auto.exit_after
            && auto.screenshot.is_some()
            && auto.frame > auto.frames_before_capture + 60
        {
            std::process::exit(0);
        }
        if auto.bench && auto.frame > 400 {
            std::process::exit(0);
        }

        // Benchmark: simulate typing edits at the end of the document and
        // measure the time until the new revision is parsed.
        if auto.bench {
            if auto.frame == 4 && !self.bench_edits_started {
                self.bench_edits_started = true;
            }
            if self.bench_edits_started && self.bench_edits_done < 40 && auto.frame >= 6 {
                if self.bench_edit_sent_at.is_none() {
                    if let Some(doc) = self.docs.get_mut(self.active) {
                        let at = doc.doc.len_bytes();
                        let tx =
                            seemd_core::Transaction::insert("Typing", at, "x").merge_key("typing");
                        let started = Instant::now();
                        if doc.doc.apply(tx).is_ok() {
                            doc.refresh_parse(&self.parse_service);
                            self.bench_edit_rev = doc.doc.revision();
                            self.bench_edits_done += 1;
                            if doc.parse_pending {
                                self.bench_edit_sent_at = Some(started);
                            } else {
                                self.bench_latency_samples
                                    .push(started.elapsed().as_secs_f32() * 1000.0);
                            }
                            // Any documents waiting on a background parse get
                            // their result recorded in poll_background.
                        }
                    }
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(4));
                }
            } else if self.bench_edits_started
                && self.bench_edits_done >= 40
                && auto.frame >= 6 + 80
                && !self.bench_report_printed
            {
                self.bench_report_printed = true;
                self.print_bench_report(&mut auto);
                if auto.exit_after {
                    self.automation = Some(auto);
                    self.quit_now(ctx);
                    return;
                }
            }
            if !self.bench_report_printed {
                ctx.request_repaint_after(Duration::from_millis(8));
            }
        }

        // Screenshot capture.
        if let Some(path) = auto.screenshot.clone() {
            if !auto.capture_requested && auto.frame >= auto.frames_before_capture {
                auto.capture_requested = true;
                let frames = auto.frame_times_ms.len();
                let avg = if frames > 0 {
                    auto.frame_times_ms.iter().sum::<f32>() / frames as f32
                } else {
                    0.0
                };
                let path_for_cb = path.clone();
                ctx.request_screenshot(move |img| {
                    let (w, h) = (img.size()[0], img.size()[1]);
                    let raw: Vec<u8> = img.pixels().iter().flat_map(|p| p.to_array()).collect();
                    match std::fs::File::create(&path_for_cb) {
                        Ok(file) => {
                            let enc = image::codecs::png::PngEncoder::new(file);
                            use image::ImageEncoder;
                            let _ = enc.write_image(
                                &raw,
                                w as u32,
                                h as u32,
                                image::ExtendedColorType::Rgba8,
                            );
                            println!(
                                "SCREENSHOT_SAVED {} {}x{} frames={} avg_frame_ms={:.2}",
                                path_for_cb.display(),
                                w,
                                h,
                                frames,
                                avg
                            );
                        }
                        Err(err) => eprintln!("SCREENSHOT_FAILED {}: {err}", path_for_cb.display()),
                    }
                });
                ctx.request_repaint();
            }
            if auto.capture_requested && auto.frame <= auto.frames_before_capture + 8 {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            if auto.capture_requested
                && auto.frame > auto.frames_before_capture + 8
                && auto.exit_after
            {
                auto.capture_done = true;
                self.automation = Some(auto);
                self.quit_now(ctx);
                return;
            }
            if auto.capture_requested
                && auto.exit_after
                && auto.frame > auto.frames_before_capture + 24
            {
                // Hard exit fallback for headless automation runs.
                std::process::exit(0);
            }
        }
        self.automation = Some(auto);
    }

    fn print_bench_report(&mut self, auto: &mut crate::automation::Automation) {
        let startup = auto.first_frame_ms.unwrap_or(0.0);
        let mut times: Vec<f32> = auto.frame_times_ms.clone();
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let pct = |p: f32| -> f32 {
            if times.is_empty() {
                0.0
            } else {
                times[((times.len() - 1) as f32 * p) as usize]
            }
        };
        let mut lat = self.bench_latency_samples.clone();
        lat.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let lat_pct = |p: f32| -> f32 {
            if lat.is_empty() {
                0.0
            } else {
                lat[((lat.len() - 1) as f32 * p) as usize]
            }
        };
        let doc = self.active_doc();
        let (bytes, lines, blocks) = doc
            .map(|d| (d.doc.len_bytes(), d.doc.line_count(), d.parsed.blocks.len()))
            .unwrap_or((0, 0, 0));
        let mem = process_memory_mb();
        let (max_idx, max_val) = auto
            .frame_times_ms
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(i, v)| (i, *v))
            .unwrap_or((0, 0.0));
        let report = format!(
            "{{\n  \"startup_ms\": {:.2},\n  \"document_bytes\": {},\n  \"document_lines\": {},\n  \"document_blocks\": {},\n  \"frames\": {},\n  \"frame_ms_p50\": {:.2},\n  \"frame_ms_p90\": {:.2},\n  \"frame_ms_p99\": {:.2},\n  \"frame_ms_max\": {:.2},\n  \"frame_max_index\": {},\n  \"edit_to_parse_ms_p50\": {:.2},\n  \"edit_to_parse_ms_p95\": {:.2},\n  \"edit_samples\": {},\n  \"memory_mb\": {:.1}\n}}\n",
            startup, bytes, lines, blocks, times.len(), pct(0.5), pct(0.9), pct(0.99), max_val, max_idx, lat_pct(0.5), lat_pct(0.95), lat.len(), mem
        );
        print!("BENCH_REPORT {report}");
        if let Some(out) = &auto.bench_out {
            let _ = std::fs::write(out, &report);
        }
    }
}

/// Current process resident memory in MiB (best effort, no extra crates).
pub fn process_memory_mb() -> f32 {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut core::ffi::c_void;
        }
        #[link(name = "psapi")]
        extern "system" {
            fn GetProcessMemoryInfo(
                process: *mut core::ffi::c_void,
                counters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }
        unsafe {
            let mut counters: ProcessMemoryCounters = std::mem::zeroed();
            counters.cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
            if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
                return counters.working_set_size as f32 / (1024.0 * 1024.0);
            }
        }
        0.0
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
            for line in status.lines() {
                if let Some(rest) = line.strip_prefix("VmRSS:") {
                    if let Some(kb) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<f32>().ok())
                    {
                        return kb / 1024.0;
                    }
                }
            }
        }
        0.0
    }
    #[cfg(target_os = "macos")]
    {
        // Best effort: use `ps` would spawn a process; report 0 when unknown.
        0.0
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        0.0
    }
}

/// Translate a `--keys` token into an egui input event like a real key press.
fn inject_key_token(ctx: &egui::Context, token: &str) {
    if let Some(text) = token.strip_prefix("text:") {
        ctx.input_mut(|i| i.events.push(egui::Event::Text(text.to_string())));
        return;
    }
    let (mods, name) = if let Some(rest) = token.strip_prefix("Ctrl+") {
        (egui::Modifiers::COMMAND, rest)
    } else if let Some(rest) = token.strip_prefix("Shift+") {
        (egui::Modifiers::SHIFT, rest)
    } else {
        (egui::Modifiers::NONE, token)
    };
    let (key, text) = match name {
        "Enter" => (egui::Key::Enter, "\n"),
        "Escape" | "Esc" => (egui::Key::Escape, ""),
        "Tab" => (egui::Key::Tab, "\t"),
        "Backspace" => (egui::Key::Backspace, ""),
        "Delete" => (egui::Key::Delete, ""),
        "ArrowUp" | "Up" => (egui::Key::ArrowUp, ""),
        "ArrowDown" | "Down" => (egui::Key::ArrowDown, ""),
        "ArrowLeft" | "Left" => (egui::Key::ArrowLeft, ""),
        "ArrowRight" | "Right" => (egui::Key::ArrowRight, ""),
        "Space" => (egui::Key::Space, " "),
        _ => {
            let upper = name.to_ascii_uppercase();
            let Some(ch) = upper.chars().next() else {
                return;
            };
            let Some(key) = egui::Key::from_name(&upper.to_string()) else {
                return;
            };
            let t: &'static str = match ch {
                'A' => "a",
                'B' => "b",
                'C' => "c",
                'D' => "d",
                'E' => "e",
                'H' => "h",
                'I' => "i",
                'K' => "k",
                'N' => "n",
                'O' => "o",
                'S' => "s",
                'W' => "w",
                'X' => "x",
                'Y' => "y",
                'Z' => "z",
                _ => "",
            };
            (key, t)
        }
    };
    let mut modifiers = mods;
    // Ctrl+Shift+X and similar: allow Shift for letters with Ctrl.
    let _ = &mut modifiers;
    ctx.input_mut(|i| {
        i.events.push(egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        });
        if key == egui::Key::Enter && modifiers == egui::Modifiers::NONE {
            i.events.push(egui::Event::Text("\n".to_string()));
        }
        if key == egui::Key::Space && modifiers == egui::Modifiers::NONE {
            i.events.push(egui::Event::Text(" ".to_string()));
        }
    });
    let _ = text;
    let _ = &mut modifiers;
}
