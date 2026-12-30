use super::*;
use crate::app::AfterSave;
use crate::theme::Theme;

#[cfg(test)]
mod tests;

fn detail(ui: &mut Ui, theme: &Theme, text: impl Into<String>) -> egui::Response {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(FontId::new(fonts::fs(13.5), fonts::ui()))
                .color(theme.palette.text_secondary),
        )
        .wrap()
        .selectable(true),
    )
}

fn footer(ui: &mut Ui, theme: &Theme, buttons: impl FnOnce(&mut Ui)) {
    ui.add_space(10.0 * theme.unit());
    widgets::h_separator(ui, theme);
    ui.add_space(8.0 * theme.unit());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0 * theme.unit();
        buttons(ui);
    });
}

fn cancel(ui: &mut Ui, theme: &Theme, opening: bool) -> bool {
    let button = widgets::button(ui, theme, "Cancel", None, ButtonKind::Ghost);
    if opening {
        button.request_focus();
    }
    button.clicked()
}

impl LiltMdApp {
    pub(crate) fn cancel_modal(&mut self) {
        self.cancel_pending_close();
        self.modal = match self.modal.take() {
            Some(Modal::ReplacePreset {
                from: Some(from),
                name,
            }) => Some(Modal::RenamePreset { from, to: name }),
            Some(Modal::ReplacePreset { from: None, name }) => Some(Modal::SavePreset { name }),
            None => {
                // Dismiss the prompt, not the snapshots on disk.
                self.recovery_prompts.clear();
                None
            }
            _ => None,
        };
    }

    pub fn show_modals(&mut self, ctx: &egui::Context) {
        if self.modal.is_none() && self.recovery_prompts.is_empty() {
            self.modal_id = None;
            if let Some(id) = self.focus_before_modal.take() {
                ctx.memory_mut(|m| m.request_focus(id));
            }
            return;
        }
        let theme = self.theme;
        let u = theme.unit();
        let id = Id::new(("dialog", self.modal.as_ref().map(std::mem::discriminant)));
        if self.modal_id.is_none() {
            self.focus_before_modal = ctx.memory(|m| m.focused());
        }
        let opening = self.modal_id.replace(id) != Some(id);
        let width = if self.modal.is_none() { 480.0 } else { 400.0 };
        egui::Modal::new(id)
            .frame(widgets::dialog_frame(&theme, 22.0 * u))
            .backdrop_color(theme.palette.overlay)
            .show(ctx, |ui| {
                ui.set_width((width * u).min(ctx.content_rect().width() - 68.0 * u));
                ui.spacing_mut().item_spacing.y = 5.0 * u;
                // Move the form out and put the edited value back, never a pre-edit clone.
                let Some(mut modal) = self.modal.take() else {
                    self.recovery_dialog(ui, opening);
                    return;
                };
                let mut keep = true;
                let mut cancelled = false;
                match &mut modal {
                    Modal::ConfirmCloseDoc { doc_id } => {
                        let Some(index) = self.docs.iter().position(|doc| doc.doc.id == *doc_id) else {
                            self.finish_close_doc(*doc_id);
                            return;
                        };
                        let title = self.docs[index].title.clone();
                        widgets::dialog_title(ui, &theme, "Save changes before closing?");
                        scroll_details(ui, |ui| {
                            detail(ui, &theme, format!("If you discard your changes, edits to “{title}” will be lost."));
                        });
                        footer(ui, &theme, |ui| {
                            if widgets::button(ui, &theme, "Save", None, ButtonKind::Primary).clicked() {
                                let path = self.save_path(index);
                                if self.save_chosen_document(index, path, AfterSave::Close).is_some() {
                                    keep = false;
                                }
                            }
                            cancelled = cancel(ui, &theme, opening);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::button(ui, &theme, "Discard", None, ButtonKind::Danger).clicked() {
                                    self.finish_close_doc(*doc_id);
                                    keep = false;
                                }
                            });
                        });
                    }
                    Modal::ConfirmQuit => {
                        widgets::dialog_title(ui, &theme, "Save changes before quitting?");
                        let n = self.docs.iter().filter(|d| d.is_dirty()).count();
                        detail(ui, &theme, format!("{n} {} unsaved changes.", if n == 1 { "document has" } else { "documents have" }));
                        footer(ui, &theme, |ui| {
                            if widgets::button(ui, &theme, "Save all", None, ButtonKind::Primary).clicked() {
                                keep = false;
                                self.save_all_and_quit(ctx);
                            }
                            cancelled = cancel(ui, &theme, opening);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if widgets::button(ui, &theme, "Discard & quit", None, ButtonKind::Danger).clicked() {
                                    keep = false;
                                    self.quit_now(ctx);
                                }
                            });
                        });
                    }
                    Modal::SaveFailed { doc_id, path, error, after } => {
                        let Some(index) = self.docs.iter().position(|d| d.doc.id == *doc_id) else { return; };
                        widgets::dialog_title(ui, &theme, "Could not save document");
                        scroll_details(ui, |ui| {
                            detail(ui, &theme, format!("“{}” is still open. Retry or choose a different location.", self.docs[index].title));
                            detail(ui, &theme, path.display().to_string());
                            detail(ui, &theme, error.as_str());
                        });
                        footer(ui, &theme, |ui| {
                            let retry = widgets::button(ui, &theme, "Retry", None, ButtonKind::Primary);
                            let save_as = widgets::button(ui, &theme, "Save as…", None, ButtonKind::Secondary);
                            cancelled = cancel(ui, &theme, opening);
                            let destination = if retry.clicked() { Some(path.clone()) } else if save_as.clicked() {
                                self.choose_save_path(index)
                            } else { None };
                            if let Some(saved) = self.save_chosen_document(index, destination, *after) {
                                keep = false;
                                if saved && *after == AfterSave::Quit {
                                    self.save_all_and_quit(ctx);
                                }
                            }
                        });
                    }
                    Modal::SavePreset { name } => {
                        widgets::dialog_title(ui, &theme, "Save workspace preset");
                        detail(ui, &theme, "Save the current pane layout as a preset.");
                        let (submit, cancel) = preset_form(ui, &theme, name, None, opening);
                        cancelled = cancel;
                        if submit {
                            keep = false;
                            self.submit_preset(None, name.trim());
                        }
                    }
                    Modal::RenamePreset { from, to } => {
                        widgets::dialog_title(ui, &theme, "Rename workspace preset");
                        let (submit, cancel) = preset_form(ui, &theme, to, Some(from), opening);
                        cancelled = cancel;
                        if submit {
                            keep = false;
                            self.submit_preset(Some(from), to.trim());
                        }
                    }
                    Modal::ReplacePreset { from, name } => {
                        widgets::dialog_title(ui, &theme, "Replace existing preset?");
                        scroll_details(ui, |ui| {
                            detail(ui, &theme, format!("The layout saved as “{name}” will be replaced. This cannot be undone."));
                        });
                        footer(ui, &theme, |ui| {
                            cancelled = cancel(ui, &theme, opening);
                            if widgets::button(ui, &theme, "Replace preset", None, ButtonKind::Danger).clicked() {
                                keep = false;
                                self.write_preset(from.as_deref(), name);
                            }
                        });
                    }
                    Modal::DeletePreset { name } => {
                        widgets::dialog_title(ui, &theme, "Delete workspace preset?");
                        scroll_details(ui, |ui| {
                            detail(ui, &theme, format!("The saved layout “{name}” will be deleted. Your documents won’t change."));
                        });
                        footer(ui, &theme, |ui| {
                            cancelled = cancel(ui, &theme, opening);
                            if widgets::button(ui, &theme, "Delete preset", None, ButtonKind::Danger).clicked() {
                                keep = false;
                                self.delete_preset(name);
                            }
                        });
                    }
                    Modal::UnsavedOpen { path } => {
                        widgets::dialog_title(ui, &theme, "Open another file?");
                        detail(ui, &theme, "Your unsaved changes will stay open in their tab.");
                        scroll_details(ui, |ui| { detail(ui, &theme, path.display().to_string()); });
                        footer(ui, &theme, |ui| {
                            if widgets::button(ui, &theme, "Open file", None, ButtonKind::Primary).clicked() {
                                if let Err(err) = self.open_path(path, true) {
                                    self.toast(ToastKind::Error, format!("Could not open: {err}"));
                                }
                                keep = false;
                            }
                            cancelled = cancel(ui, &theme, opening);
                        });
                    }
                    Modal::DiscardRecovery { key } => {
                        let count = if key.is_some() { 1 } else { self.recovery_prompts.len() };
                        let drafts = if count == 1 { "1 draft".to_owned() } else { format!("{count} drafts") };
                        widgets::dialog_title(ui, &theme, &format!("Discard {drafts}?"));
                        detail(ui, &theme, "This permanently deletes the recovery data. You can’t undo this.");
                        if let Some(snap) = self.recovery_prompts.iter().find(|s| Some(&s.key) == key.as_ref()) {
                            scroll_details(ui, |ui| { draft_details(ui, &theme, snap); });
                        }
                        footer(ui, &theme, |ui| {
                            cancelled = cancel(ui, &theme, opening);
                            if widgets::button(ui, &theme, &format!("Discard {drafts}"), None, ButtonKind::Danger).clicked() {
                                keep = false;
                                self.discard_drafts(key.as_deref());
                            }
                        });
                    }
                }
                if keep { self.modal = Some(modal); }
                if cancelled { self.cancel_modal(); }
            });
    }

    fn submit_preset(&mut self, from: Option<&str>, name: &str) {
        if self.cfg.custom_presets.contains_key(name) {
            self.modal = Some(Modal::ReplacePreset {
                from: from.map(str::to_owned),
                name: name.to_owned(),
            });
        } else {
            self.write_preset(from, name);
        }
    }

    fn write_preset(&mut self, from: Option<&str>, name: &str) {
        if let Some(from) = from {
            if let Some(layout) = self.cfg.custom_presets.remove(from) {
                self.cfg.custom_presets.insert(name.to_owned(), layout);
                if self.cfg.active_preset == from {
                    self.cfg.active_preset = name.to_owned();
                }
                self.cfg_dirty = true;
            }
        } else {
            self.save_current_preset(name);
        }
    }

    fn recovery_dialog(&mut self, ui: &mut Ui, opening: bool) {
        let theme = self.theme;
        let u = theme.unit();
        widgets::dialog_title(ui, &theme, "Recover unsaved work?");
        detail(
            ui,
            &theme,
            "Restore drafts from your last session or keep them for later.",
        );
        ui.add_space(4.0 * u);
        let mut restore = None;
        let height = (ui.ctx().content_rect().height() - 190.0 * u).clamp(90.0 * u, 360.0 * u);
        ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (index, snap) in self.recovery_prompts.iter().enumerate() {
                    ui.push_id(&snap.key, |ui| {
                        egui::Frame::new()
                            .fill(theme.palette.bg_subtle)
                            .corner_radius(theme.radius(6))
                            .inner_margin((10.0 * u) as i8)
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                draft_details(ui, &theme, snap);
                                ui.horizontal(|ui| {
                                    if widgets::button(
                                        ui,
                                        &theme,
                                        "Restore",
                                        None,
                                        ButtonKind::Primary,
                                    )
                                    .clicked()
                                    {
                                        restore = Some(index);
                                    }
                                    if widgets::button(
                                        ui,
                                        &theme,
                                        "Discard",
                                        None,
                                        ButtonKind::Danger,
                                    )
                                    .clicked()
                                    {
                                        self.modal = Some(Modal::DiscardRecovery {
                                            key: Some(snap.key.clone()),
                                        });
                                    }
                                });
                            });
                    });
                }
            });
        footer(ui, &theme, |ui| {
            let later = widgets::button(ui, &theme, "Decide later", None, ButtonKind::Secondary);
            if opening {
                later.request_focus();
            }
            if later.clicked() {
                self.recovery_prompts.clear();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::button(ui, &theme, "Discard all", None, ButtonKind::Danger).clicked() {
                    self.modal = Some(Modal::DiscardRecovery { key: None });
                }
            });
        });
        if let Some(index) = restore {
            let snap = self.recovery_prompts.remove(index);
            let mut open = OpenDoc::from_recovery(&snap);
            // Keep the original snapshot until this document is saved or discarded.
            open.recovery_key = snap.key;
            self.docs.push(open);
            self.switch_doc(self.docs.len() - 1);
            self.toast(ToastKind::Info, format!("Restored “{}”", snap.title));
        }
    }

    fn discard_drafts(&mut self, key: Option<&str>) {
        let mut failure = None;
        self.recovery_prompts.retain(|snap| {
            if key.is_some_and(|k| k != snap.key) {
                return true;
            }
            self.snapshots.cancel(&snap.key);
            if let Err(err) = self.recovery.remove_snapshot(&snap.key) {
                failure = Some(format!("Could not discard “{}”: {err}", snap.title));
                return true;
            }
            false
        });
        if let Some(message) = failure {
            self.toast(ToastKind::Error, message);
        }
    }
}

fn scroll_details(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical()
        .max_height(ui.ctx().content_rect().height() * 0.36)
        .auto_shrink([false, true])
        .show(ui, content);
}

fn draft_details(ui: &mut Ui, theme: &Theme, snap: &RecoverySnapshot) {
    ui.label(
        RichText::new(&snap.title)
            .font(FontId::new(fonts::fs(14.0), fonts::ui_semibold()))
            .color(theme.palette.text_primary),
    );
    if let Some(path) = &snap.path {
        detail(ui, theme, path.display().to_string());
    }
}

fn preset_form(
    ui: &mut Ui,
    theme: &Theme,
    name: &mut String,
    from: Option<&str>,
    opening: bool,
) -> (bool, bool) {
    ui.add_space(6.0 * theme.unit());
    let label = detail(ui, theme, "Preset name");
    let response = widgets::input_field(
        ui,
        theme,
        ui.make_persistent_id("preset-name"),
        name,
        "e.g. Research",
        ui.available_width(),
        opening,
    )
    .labelled_by(label.id);
    let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let trimmed = name.trim();
    let reserved = workspace::PRESETS
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case(trimmed));
    let valid = !trimmed.is_empty() && !reserved && Some(trimmed) != from;
    if !valid {
        detail(
            ui,
            theme,
            if reserved {
                "Choose a name other than a built-in preset."
            } else if trimmed.is_empty() {
                "Enter a name with at least one non-space character."
            } else {
                "Enter a different name."
            },
        );
        if enter {
            response.request_focus();
        }
    }
    let mut submit = false;
    let mut cancelled = false;
    footer(ui, theme, |ui| {
        ui.add_enabled_ui(valid, |ui| {
            let action = if from.is_some() {
                "Rename"
            } else {
                "Save preset"
            };
            submit = widgets::button(ui, theme, action, None, ButtonKind::Primary).clicked();
        });
        cancelled = cancel(ui, theme, false);
    });
    (valid && (submit || enter), cancelled)
}
