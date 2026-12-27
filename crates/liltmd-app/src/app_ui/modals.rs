use super::*;

impl LiltMdApp {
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
                                        let new_key = liltmd_core::files::recovery_key(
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
                                            let new_key = liltmd_core::files::recovery_key(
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
                    "LiltMD found drafts from your last session that were not saved to disk.",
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
}
