use super::*;

impl LiltMdApp {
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
        let has_doc = !self.docs.is_empty() && self.can_edit();
        let groups = self.cfg.toolbar_groups.clone();
        let theme = self.theme;

        let u = self.theme.unit();
        let current_label = if has_doc {
            self.active_doc()
                .map(crate::commands::current_block_label)
                .unwrap_or_else(|| "Paragraph".into())
        } else {
            "Paragraph".to_string()
        };
        let layout_label = "Layout";
        let label_font = FontId::new(fonts::fs(12.5), fonts::ui_medium());
        let block_label_w = ui
            .painter()
            .layout_no_wrap(current_label.clone(), label_font.clone(), p.text_primary)
            .size()
            .x;
        let preset_w = ui
            .painter()
            .layout_no_wrap(layout_label.into(), label_font, p.text_primary)
            .size()
            .x;
        let fit = choose_toolbar_fit(rect.width(), u, block_label_w, preset_w, &groups, has_doc);
        let overflow = toolbar_overflow_needed(fit, &groups, has_doc);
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

            if self.active_view == Some(Pane::Preview) {
                if rect.width() > 480.0 * u {
                    ui.label(
                        RichText::new("Preview active")
                            .font(FontId::new(fonts::fs(12.5), fonts::ui_medium()))
                            .color(p.text_primary),
                    );
                    widgets::v_separator(ui, &theme);
                }
                ui.label(
                    RichText::new(egui_phosphor::regular::COPY)
                        .font(widgets::phosphor(16.0))
                        .color(p.text_secondary),
                );
                ui.add_space(4.0 * u);
                ui.label(
                    RichText::new("Select text to copy")
                        .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                        .color(p.text_secondary),
                );
                if rect.width() > 480.0 * u {
                    widgets::kbd(ui, &theme, "Ctrl+C");
                }
            }
            if groups.file && has_doc {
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
            if groups.format && has_doc && fit.format {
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
            if groups.block && has_doc && fit.block {
                sep(ui, &mut first);
                let resp = widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::PARAGRAPH,
                    if fit.block_label {
                        Some(&current_label)
                    } else {
                        None
                    },
                    "Turn block into…",
                    false,
                );
                egui::Popup::menu(&resp)
                    .frame(self.menu_popup_frame())
                    .show(|ui| {
                        let width = 230.0 * u;
                        Self::scroll_menu(ui, "block-menu-scroll", width, |ui| {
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
                                let shortcut = format!("Ctrl+{level}");
                                if widgets::menu_item(
                                    ui,
                                    &theme,
                                    None,
                                    &format!("Heading {level}"),
                                    Some(&shortcut),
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
                                    liltmd_core::BlockPrefix::Bullet,
                                    egui_phosphor::regular::LIST_BULLETS,
                                    "Bullet list",
                                ),
                                (
                                    liltmd_core::BlockPrefix::Ordered,
                                    egui_phosphor::regular::LIST_NUMBERS,
                                    "Numbered list",
                                ),
                                (
                                    liltmd_core::BlockPrefix::Task,
                                    egui_phosphor::regular::CHECK_SQUARE,
                                    "Task list",
                                ),
                                (
                                    liltmd_core::BlockPrefix::Quote,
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
                    });
                if fit.prefix {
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
                        crate::commands::toggle_block_prefix(
                            self,
                            liltmd_core::BlockPrefix::Bullet,
                        );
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
                        crate::commands::toggle_block_prefix(
                            self,
                            liltmd_core::BlockPrefix::Ordered,
                        );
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
                        crate::commands::toggle_block_prefix(self, liltmd_core::BlockPrefix::Task);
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
                        crate::commands::toggle_block_prefix(self, liltmd_core::BlockPrefix::Quote);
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
            }
            if groups.insert && has_doc && fit.insert {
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
                    crate::commands::insert_snippet(self, &liltmd_core::edit::table_snippet(3));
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

            if overflow {
                sep(ui, &mut first);
                let resp = widgets::toolbar_button(
                    ui,
                    &theme,
                    egui_phosphor::regular::DOTS_THREE,
                    None,
                    "More actions",
                    false,
                );
                egui::Popup::menu(&resp)
                    .frame(self.menu_popup_frame())
                    .show(|ui| {
                        self.show_toolbar_overflow_menu(ui, &theme, &groups, fit, has_doc);
                    });
            }

            if groups.workspace {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0 * u);
                    let resp = widgets::toolbar_button(
                        ui,
                        &theme,
                        egui_phosphor::regular::SQUARES_FOUR,
                        fit.preset_label.then_some(layout_label),
                        "Workspace layout",
                        false,
                    );
                    egui::Popup::menu(&resp)
                        .frame(self.menu_popup_frame())
                        .show(|ui| {
                            let width = 280.0 * u;
                            Self::scroll_menu(ui, "toolbar-preset-menu-scroll", width, |ui| {
                                let names = self.preset_names();
                                for name in names {
                                    let desc = workspace::PRESETS
                                        .iter()
                                        .find(|(n, _)| *n == name)
                                        .map(|(_, d)| *d)
                                        .unwrap_or("Custom layout");
                                    let label = if name == self.cfg.active_preset {
                                        format!("{name}  ✓")
                                    } else {
                                        name.clone()
                                    };
                                    let r =
                                        widgets::menu_item(ui, &theme, None, &label, None, true);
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

    fn show_toolbar_overflow_menu(
        &mut self,
        ui: &mut Ui,
        theme: &crate::theme::Theme,
        groups: &crate::config::ToolbarGroups,
        fit: ToolbarFit,
        has_doc: bool,
    ) {
        use egui_phosphor::regular as ic;
        let width = 280.0 * theme.unit();
        let max_h = (ui.ctx().content_rect().height()
            - theme.menu_height()
            - theme.tab_height()
            - theme.toolbar_height()
            - 24.0)
            .max(160.0);
        ui.set_width(width);
        ui.set_max_height(max_h);
        egui::ScrollArea::vertical()
            .id_salt("toolbar-overflow-scroll")
            .max_width(width)
            .max_height(max_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 1.0;
                let mut first_section = true;
                if groups.format && has_doc && !fit.format {
                    widgets::section_label(ui, theme, "Format");
                    if widgets::menu_item(ui, theme, Some(ic::TEXT_B), "Bold", Some("Ctrl+B"), true)
                        .clicked()
                    {
                        self.format_inline("**");
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(ic::TEXT_ITALIC),
                        "Italic",
                        Some("Ctrl+I"),
                        true,
                    )
                    .clicked()
                    {
                        self.format_inline("*");
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(ic::TEXT_STRIKETHROUGH),
                        "Strikethrough",
                        Some("Ctrl+Shift+X"),
                        true,
                    )
                    .clicked()
                    {
                        self.format_inline("~~");
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(ic::CODE),
                        "Inline code",
                        Some("Ctrl+E"),
                        true,
                    )
                    .clicked()
                    {
                        self.format_inline("`");
                        ui.close();
                    }
                    if widgets::menu_item(ui, theme, Some(ic::LINK), "Link", Some("Ctrl+K"), true)
                        .clicked()
                    {
                        self.format_inline("[");
                        ui.close();
                    }
                    first_section = false;
                }
                if groups.block && has_doc && (!fit.block || !fit.prefix) {
                    if !first_section {
                        widgets::menu_separator(ui, theme);
                    }
                    widgets::section_label(ui, theme, "Blocks");
                    if !fit.block {
                        if widgets::menu_item(
                            ui,
                            theme,
                            Some(ic::PARAGRAPH),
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
                            let icon = match level {
                                1 => ic::TEXT_H_ONE,
                                2 => ic::TEXT_H_TWO,
                                _ => ic::TEXT_H_THREE,
                            };
                            let shortcut = format!("Ctrl+{level}");
                            if widgets::menu_item(
                                ui,
                                theme,
                                Some(icon),
                                &format!("Heading {level}"),
                                Some(&shortcut),
                                true,
                            )
                            .clicked()
                            {
                                self.set_active_block_heading(Some(level));
                                ui.close();
                            }
                        }
                    }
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
                        (liltmd_core::BlockPrefix::Task, ic::CHECK_SQUARE, "Task list"),
                        (liltmd_core::BlockPrefix::Quote, ic::QUOTES, "Quote"),
                    ] {
                        if widgets::menu_item(ui, theme, Some(icon), label, None, true).clicked() {
                            crate::commands::toggle_block_prefix(self, prefix);
                            ui.close();
                        }
                    }
                    if widgets::menu_item(ui, theme, Some(ic::CODE_BLOCK), "Code block", None, true)
                        .clicked()
                    {
                        crate::commands::insert_snippet(self, "```\n\n```\n");
                        ui.close();
                    }
                    first_section = false;
                }
                if groups.insert && has_doc && !fit.insert {
                    if !first_section {
                        widgets::menu_separator(ui, theme);
                    }
                    widgets::section_label(ui, theme, "Insert");
                    if widgets::menu_item(ui, theme, Some(ic::TABLE), "Table", None, true)
                        .clicked()
                    {
                        crate::commands::insert_snippet(
                            self,
                            &liltmd_core::edit::table_snippet(3),
                        );
                        ui.close();
                    }
                    if widgets::menu_item(ui, theme, Some(ic::IMAGE), "Image…", None, true)
                        .clicked()
                    {
                        crate::commands::insert_image_dialog(self);
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(ic::MATH_OPERATIONS),
                        "Math block",
                        None,
                        true,
                    )
                    .clicked()
                    {
                        crate::commands::insert_snippet(self, "$$\n\n$$\n");
                        ui.close();
                    }
                    if widgets::menu_item(
                        ui,
                        theme,
                        Some(ic::SHARE_NETWORK),
                        "Mermaid diagram",
                        None,
                        true,
                    )
                    .clicked()
                    {
                        crate::commands::insert_snippet(
                            self,
                            "```mermaid\nflowchart LR\n    A[Idea] --> B[Draft] --> C[Publish]\n```\n",
                        );
                        ui.close();
                    }
                }
            });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ToolbarFit {
    prefix: bool,
    insert: bool,
    format: bool,
    block: bool,
    block_label: bool,
    preset_label: bool,
}

fn toolbar_overflow_needed(
    fit: ToolbarFit,
    groups: &crate::config::ToolbarGroups,
    has_doc: bool,
) -> bool {
    let format_hidden = groups.format && has_doc && !fit.format;
    let insert_hidden = groups.insert && has_doc && !fit.insert;
    let block_hidden = groups.block && has_doc && (!fit.block || !fit.prefix);
    format_hidden || insert_hidden || block_hidden
}

fn toolbar_fit_width(
    fit: ToolbarFit,
    u: f32,
    block_label_w: f32,
    preset_w: f32,
    groups: &crate::config::ToolbarGroups,
    has_doc: bool,
    overflow: bool,
) -> f32 {
    let icon = 34.0 * u;
    let gap = 3.0 * u;
    let sep = 15.0 * u;
    let mut items: Vec<f32> = Vec::new();
    let mut first = true;
    let add_sep = |first: &mut bool, items: &mut Vec<f32>| {
        if !*first {
            items.push(sep);
        }
        *first = false;
    };
    if groups.file {
        add_sep(&mut first, &mut items);
        items.extend([icon, icon, icon]);
    }
    if groups.edit && has_doc {
        add_sep(&mut first, &mut items);
        items.extend([icon, icon]);
    }
    if groups.format && has_doc && fit.format {
        add_sep(&mut first, &mut items);
        items.extend([icon; 5]);
    }
    if groups.block && has_doc && fit.block {
        add_sep(&mut first, &mut items);
        items.push(if fit.block_label {
            46.0 * u + block_label_w
        } else {
            icon
        });
        if fit.prefix {
            items.extend([icon; 5]);
        }
    }
    if groups.insert && has_doc && fit.insert {
        add_sep(&mut first, &mut items);
        items.extend([icon; 4]);
    }
    if overflow {
        add_sep(&mut first, &mut items);
        items.push(icon);
    }
    let mut total = 12.0 * u;
    for (i, w) in items.iter().enumerate() {
        if i > 0 {
            total += gap;
        }
        total += *w;
    }
    if groups.workspace {
        if !items.is_empty() {
            total += gap;
        }
        total += 12.0 * u + icon + gap + icon + gap;
        total += if fit.preset_label {
            46.0 * u + preset_w
        } else {
            icon
        };
    }
    total
}

fn choose_toolbar_fit(
    avail: f32,
    u: f32,
    block_label_w: f32,
    preset_w: f32,
    groups: &crate::config::ToolbarGroups,
    has_doc: bool,
) -> ToolbarFit {
    let full = ToolbarFit {
        prefix: true,
        insert: true,
        format: true,
        block: true,
        block_label: true,
        preset_label: true,
    };
    let candidates = [
        full,
        ToolbarFit {
            prefix: false,
            preset_label: false,
            ..full
        },
        ToolbarFit {
            prefix: false,
            insert: false,
            block_label: false,
            preset_label: false,
            ..full
        },
        ToolbarFit {
            prefix: false,
            insert: false,
            format: false,
            block_label: false,
            preset_label: false,
            ..full
        },
        ToolbarFit {
            prefix: false,
            insert: false,
            format: false,
            block: false,
            block_label: false,
            preset_label: false,
        },
    ];
    for fit in candidates {
        let overflow = toolbar_overflow_needed(fit, groups, has_doc);
        if toolbar_fit_width(fit, u, block_label_w, preset_w, groups, has_doc, overflow) <= avail {
            return fit;
        }
    }
    candidates[candidates.len() - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_copy_hint_follows_platform_shortcuts() {
        use egui::os::OperatingSystem::{Mac, Windows};
        for (os, expected, unexpected) in [(Windows, "Ctrl+C", "Cmd+C"), (Mac, "Cmd+C", "Ctrl+C")] {
            let ctx = egui::Context::default();
            let dir = tempfile::tempdir().unwrap();
            let mut app = crate::app::screenshot_app(&ctx, dir.path());
            app.active_view = Some(crate::workspace::Pane::Preview);
            ctx.set_os(os);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(600.0);
                ui.set_height(app.theme.toolbar_height());
                app.show_toolbar(ui);
            });
            output.textures_delta.clear();
            let labels: Vec<_> = crate::app::painted_text(&output)
                .map(|text| text.galley.text().to_string())
                .collect();
            assert!(labels.iter().any(|label| label == expected), "{labels:?}");
            assert!(
                !labels.iter().any(|label| label == unexpected),
                "{labels:?}"
            );
        }
    }

    #[test]
    fn toolbar_keeps_block_and_layout_controls_visible_as_space_shrinks() {
        use egui_phosphor::regular as icon;
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.new_document();
        for (width, scale, density, overflow) in [
            (1360., 1., 1, false),
            (800., 1., 1, true),
            (1100., 1.3, 1, true),
            (680., 1.3, 2, true),
        ] {
            app.theme = crate::theme::Theme::with_scale(crate::theme::ResolvedTheme::Light, scale);
            app.theme.chrome_scale = crate::theme::Theme::density_factor(density);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                ui.set_height(app.theme.toolbar_height());
                app.show_toolbar(ui);
            });
            output.textures_delta.clear();
            let labels: Vec<_> = crate::app::painted_text(&output)
                .map(|t| {
                    let rect = t.visual_bounding_rect();
                    assert!(
                        rect.left() >= 0. && rect.right() <= width,
                        "{width}: {rect:?}"
                    );
                    t.galley.text()
                })
                .collect();
            for control in [icon::PARAGRAPH, icon::SQUARES_FOUR] {
                assert!(labels.contains(&control), "{width}: {labels:?}");
            }
            assert_eq!(labels.contains(&icon::DOTS_THREE), overflow, "{width}");
            if !overflow {
                for label in ["Layout", "Paragraph", icon::TABLE, icon::LIST_BULLETS] {
                    assert!(labels.contains(&label), "{labels:?}");
                }
            }
            if width >= 800. {
                assert!(labels.contains(&icon::TEXT_B), "{width}");
            }
        }
    }
}
