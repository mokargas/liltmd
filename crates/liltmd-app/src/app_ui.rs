//! Top-level UI composition for [`LiltMdApp`]: tab strip, menus, toolbar,
//! sidebar, dock area, banners, status bar, modals, toasts and automation.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Id, Layout, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, Ui, Vec2,
};
use egui_dock::{DockArea, DockState};
use liltmd_core::files::RecoverySnapshot;

use crate::app::{LiltMdApp, Modal, SidebarTab, ToastKind};
use crate::doc::{now_ms, ExternalState, OpenDoc};
use crate::fonts;
use crate::theme::ThemeMode;
use crate::views;
use crate::widgets::{self, ButtonKind};
use crate::workspace::{self, Pane};

mod automation;
mod menu;
mod modals;
mod notifications;
mod sidebar;
mod status;
mod tabs;
mod toolbar;

impl eframe::App for LiltMdApp {
    /// egui processes focus traversal and pointer clicks before the UI runs.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let Some(auto) = &mut self.automation else {
            return;
        };
        if auto.keys_next < auto.keys.len() && auto.frame >= auto.keys_frame {
            automation::inject_key_token(raw_input, &auto.keys[auto.keys_next]);
            auto.keys_next += 1;
            auto.keys_frame += 2;
            ctx.request_repaint();
        }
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
        self.poll_search(&ctx);
        self.setup_automation_state(&ctx);
        self.inject_automation_input(&ctx);
        let was_in_settings = self.settings_open;
        let previous_focus = ctx.memory(|m| m.focused());
        self.handle_shortcuts(&ctx);
        // The editors read raw events before egui draws the modal, including on
        // the opening frame when the document may still have keyboard focus.
        let modal_events = (self.settings_open || self.about_open)
            .then(|| ctx.input_mut(|i| std::mem::take(&mut i.events)));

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
                self.modal.get_or_insert(Modal::ConfirmQuit);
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
            let has_doc = !self.docs.is_empty();
            self.show_top_bar(ui);
            // Preserve the viewport under the pointer when a split changes focus.
            let show_toolbar = has_doc
                && self.toolbar_visible
                && self.dock.iter_all_tabs().any(|(path, pane)| {
                    matches!(pane, Pane::Source | Pane::Visual)
                        && self
                            .dock
                            .leaf(path.node_path())
                            .is_ok_and(|leaf| leaf.active == path.tab)
                });
            if show_toolbar && !self.cfg.toolbar_bottom {
                egui::Panel::top("liltmd-toolbar")
                    .exact_size(self.theme.toolbar_height())
                    .frame(
                        egui::Frame::new()
                            .fill(self.theme.palette.bg_panel)
                            .inner_margin(0),
                    )
                    .show(ui, |ui| self.show_toolbar(ui));
            }
            if self.status_bar_visible && (has_doc || self.update_notice().is_some()) {
                egui::Panel::bottom("liltmd-status")
                    .exact_size(self.theme.status_height())
                    .frame(
                        egui::Frame::new()
                            .fill(self.theme.palette.bg_panel)
                            .inner_margin(0),
                    )
                    .show(ui, |ui| self.show_status_bar(ui));
            }
            if show_toolbar && self.cfg.toolbar_bottom {
                egui::Panel::bottom("liltmd-toolbar-bottom")
                    .exact_size(self.theme.toolbar_height())
                    .frame(
                        egui::Frame::new()
                            .fill(self.theme.palette.bg_panel)
                            .inner_margin(0),
                    )
                    .show(ui, |ui| self.show_toolbar(ui));
            }
            if has_doc && self.sidebar_visible {
                let u = self.theme.unit();
                let vp_w = ctx.content_rect().width();
                let sidebar_min = 190.0 * u;
                let sidebar_default = (240.0 * u).min(vp_w * 0.42).max(sidebar_min);
                let sidebar_max = (440.0 * u).min(vp_w * 0.6).max(sidebar_default);
                egui::Panel::left("liltmd-sidebar")
                    .resizable(true)
                    .default_size(sidebar_default)
                    .size_range(sidebar_min..=sidebar_max)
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
        if let Some(events) = modal_events {
            ctx.input_mut(|i| i.events = events);
        }
        if self.settings_open && !was_in_settings {
            self.focus_before_settings = previous_focus;
        }
        // Restore only on a frame without the modal. egui ignores background
        // focus when registering widgets under the previous frame's modal.
        if !self.settings_open && !self.about_open && !self.update_open {
            if let Some(id) = self.focus_before_settings.take() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
        }
        self.show_settings_window(&ctx);
        if was_in_settings && !self.settings_open {
            ctx.request_repaint();
        }
        self.show_shortcuts_window(&ctx);
        self.show_about_window(&ctx);
        self.show_update_window(&ctx);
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

impl LiltMdApp {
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
            .id(Id::new("liltmd-dock"))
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
        let previous = self.active_view;
        self.sync_active_view();
        if previous != self.active_view {
            if !self.can_edit() {
                ui.memory_mut(|m| m.stop_text_input());
            }
            ui.ctx().request_repaint();
        }
    }

    pub fn show_focus_mode(&mut self, ui: &mut Ui) {
        let Some(pane) = self.active_view else { return };
        let bounds = ui.max_rect();
        self.show_pane(ui, pane);

        let now = ui.input(|input| input.time);
        let until = match self.focus_cue {
            Some((previous, until)) if previous == pane => until,
            _ => {
                self.focus_cue = Some((pane, now + 2.0));
                now + 2.0
            }
        };
        if now >= until {
            return;
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(until - now));

        // Paint only: the cue must not move the document or intercept selections.
        let p = self.theme.palette;
        let u = self.theme.unit();
        let galley = ui.painter().layout_no_wrap(
            format!("{}    Esc to exit Focus", pane.title()),
            FontId::new(fonts::fs(12.5), fonts::ui_medium()),
            p.text_primary,
        );
        let rect = Align2::RIGHT_BOTTOM
            .anchor_size(bounds.right_bottom() - Vec2::splat(22.0 * u), galley.size());
        ui.painter().rect_filled(
            rect.expand2(Vec2::new(10.0, 6.0) * u),
            self.theme.radius(self.theme.metrics.radius_sm),
            p.bg_panel,
        );
        ui.painter().galley(rect.min, galley, p.text_primary);
    }
}
