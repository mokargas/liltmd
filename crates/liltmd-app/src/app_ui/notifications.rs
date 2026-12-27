use super::*;

impl LiltMdApp {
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

    pub fn show_toasts(&mut self, ctx: &egui::Context) {
        let now = now_ms();
        self.toasts
            .retain(|t| now.saturating_sub(t.created_ms) < 3800);
        if self.toasts.is_empty() {
            return;
        }
        let p = self.theme.palette;
        let theme = self.theme;
        let u = theme.unit();
        let max_w = (420.0 * u)
            .min(ctx.content_rect().width() - 36.0)
            .max(200.0);
        let mut dismiss: Option<u64> = None;
        egui::Area::new(Id::new("liltmd-toasts"))
            .anchor(Align2::RIGHT_BOTTOM, [-18.0, -40.0])
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                ui.set_max_width(max_w);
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
                        .inner_margin(egui::Margin::symmetric((12.0 * u) as i8, (8.0 * u) as i8))
                        .shadow(egui::Shadow {
                            offset: [0, 4],
                            blur: 14,
                            spread: 0,
                            color: p.shadow,
                        })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0 * u;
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
}
