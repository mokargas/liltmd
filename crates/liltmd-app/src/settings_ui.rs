//! Settings, keyboard shortcuts and about windows.

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    Vec2,
};

use crate::app::LiltMdApp;
use crate::fonts;
use crate::theme::{DocFont, ThemeMode};
use crate::widgets::{self, ButtonKind};

impl LiltMdApp {
    fn window_frame(&self, margin: f32) -> egui::Frame {
        let p = self.theme.palette;
        egui::Frame::new()
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(self.theme.radius(self.theme.metrics.radius_lg))
            .inner_margin(egui::Margin::same(margin.round() as i8))
            .shadow(egui::Shadow {
                offset: [0, 10],
                blur: 28,
                spread: 0,
                color: p.shadow,
            })
    }

    pub fn show_settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = self.settings_open;
        let theme = self.theme;
        let p = theme.palette;
        let u = theme.unit();
        let anchor_y = theme.tab_height() + 8.0;
        let geo = responsive_window(ctx.content_rect().size(), u, 404.0, 760.0, anchor_y, 28.0);
        let frame = self.window_frame(geo.margin);
        egui::Window::new("Settings")
            .open(&mut open)
            .anchor(Align2::RIGHT_TOP, [-14.0, anchor_y])
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(frame)
            .default_width(geo.content_w)
            .max_width(geo.content_w)
            .default_height(geo.outer_h)
            .max_height(geo.outer_h)
            .show(ctx, |ui| {
                ui.set_width(geo.content_w);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Settings")
                            .font(FontId::new(fonts::fs(16.0), fonts::ui_semibold()))
                            .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            &theme,
                            egui_phosphor::regular::X,
                            "Close settings",
                            false,
                            28.0,
                            14.0,
                        )
                        .clicked()
                        {
                            self.settings_open = false;
                        }
                    });
                });
                ui.add_space(8.0 * u);
                egui::ScrollArea::vertical()
                    .id_salt("settings-scroll")
                    .max_height(geo.scroll_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0 * u;
                        let step_w = widgets::stepper_width(&theme);
                        let switch_w = widgets::switch_width(&theme);

                        widgets::section_label(ui, &theme, "Appearance");
                        let theme_modes = ["System", "Light", "Dark"];
                        let theme_modes_w = widgets::segmented_width(ui, &theme, &theme_modes);
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Theme mode",
                            "Follow the system or force light / dark",
                            theme_modes_w,
                            |ui| {
                                let selected = match self.cfg.theme {
                                    ThemeMode::System => 0,
                                    ThemeMode::Light => 1,
                                    ThemeMode::Dark => 2,
                                };
                                if let Some(idx) =
                                    widgets::segmented(ui, &theme, &theme_modes, selected)
                                {
                                    let mode = match idx {
                                        0 => ThemeMode::System,
                                        1 => ThemeMode::Light,
                                        _ => ThemeMode::Dark,
                                    };
                                    self.set_theme_mode(mode, ui.ctx());
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Interface scale",
                            "Scales interface text, icons, control heights and toolbar padding",
                            step_w,
                            |ui| {
                                let mut percent = (self.cfg.typography.ui_scale * 100.0).round();
                                if widgets::stepper(ui, &theme, &mut percent, 80.0, 130.0, 5.0, "%")
                                {
                                    self.set_ui_scale(percent / 100.0, ui.ctx());
                                }
                            },
                        );
                        let density_options = ["Compact", "Regular", "Roomy"];
                        let density_w = widgets::segmented_width(ui, &theme, &density_options);
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Interface density",
                            "Padding and spacing inside toolbars, menus and panels",
                            density_w,
                            |ui| {
                                let selected = self.cfg.toolbar_density.min(2) as usize;
                                if let Some(idx) =
                                    widgets::segmented(ui, &theme, &density_options, selected)
                                {
                                    self.set_toolbar_density(idx as u8, ui.ctx());
                                }
                            },
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Theme set")
                                .font(FontId::new(fonts::fs(12.5), fonts::ui_medium()))
                                .color(p.text_primary),
                        );
                        ui.add_space(2.0);
                        let families = crate::themes::family_list(&self.custom_themes);
                        let mut pick: Option<String> = None;
                        for (id, label) in &families {
                            let active = self.cfg.theme_family == *id;
                            let (lb, la, db, da) =
                                crate::themes::family_swatches(id, &self.custom_themes);
                            if theme_set_row(ui, &theme, label, lb, la, db, da, active).clicked() {
                                pick = Some(id.clone());
                            }
                        }
                        if let Some(id) = pick {
                            self.set_theme_family(&id, ui.ctx());
                        }
                        ui.add_space(2.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if widgets::button(
                                ui,
                                &theme,
                                "Reload theme files",
                                None,
                                ButtonKind::Ghost,
                            )
                            .on_hover_text("Re-read <data dir>/themes/*.json")
                            .clicked()
                            {
                                self.reload_custom_themes(ui.ctx());
                                let n = self.custom_themes.len();
                                self.toast(
                                    crate::app::ToastKind::Info,
                                    format!(
                                        "Loaded {n} custom theme{}",
                                        if n == 1 { "" } else { "s" }
                                    ),
                                );
                            }
                            if widgets::button(
                                ui,
                                &theme,
                                "Save current as theme file",
                                None,
                                ButtonKind::Ghost,
                            )
                            .on_hover_text(
                                "Writes the active colours to a JSON file in the themes folder that you can edit and reload",
                            )
                            .clicked()
                            {
                                self.save_current_theme_as_file(ui.ctx());
                            }
                            if widgets::button(ui, &theme, "Open themes folder", None, ButtonKind::Ghost)
                                .clicked()
                            {
                                self.open_themes_folder();
                            }
                        });
                        for err in &self.theme_load_errors {
                            ui.label(
                                RichText::new(err)
                                    .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                    .color(p.danger),
                            );
                        }
                        ui.label(
                            RichText::new(
                                "Custom themes are JSON files with name, dark and hex colours (bg_app, bg_panel, bg_editor, bg_elevated, text, muted, accent, border, code_bg).",
                            )
                            .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                            .color(p.text_tertiary),
                        );
                        ui.add_space(4.0 * u);
                        widgets::h_separator(ui, &theme);
                        ui.add_space(4.0 * u);

                        widgets::section_label(ui, &theme, "Typography & reading");
                        let font_options = ["Serif", "Sans", "Mono"];
                        let font_w = widgets::segmented_width(ui, &theme, &font_options);
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Body typeface",
                            "Typeface for document text: Spectral serif, Fira Sans or IBM Plex Mono",
                            font_w,
                            |ui| {
                                let selected = match self.cfg.typography.doc_font {
                                    DocFont::Serif => 0,
                                    DocFont::Sans => 1,
                                    DocFont::Mono => 2,
                                };
                                if let Some(idx) =
                                    widgets::segmented(ui, &theme, &font_options, selected)
                                {
                                    self.cfg.typography.doc_font = DocFont::all()[idx];
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Document size",
                            "Base font size in pixels",
                            step_w,
                            |ui| {
                                if widgets::stepper(
                                    ui,
                                    &theme,
                                    &mut self.cfg.typography.doc_font_size,
                                    13.0,
                                    26.0,
                                    1.0,
                                    "px",
                                ) {
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Reading width",
                            "Maximum width of the document column",
                            step_w,
                            |ui| {
                                if widgets::stepper(
                                    ui,
                                    &theme,
                                    &mut self.cfg.typography.reading_width,
                                    480.0,
                                    1200.0,
                                    40.0,
                                    "px",
                                ) {
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        let density_opts = ["Compact", "Cosy", "Airy"];
                        let density_opts_w = widgets::segmented_width(ui, &theme, &density_opts);
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Density",
                            "Spacing between blocks and lines",
                            density_opts_w,
                            |ui| {
                                let selected = self.cfg.typography.density.min(2) as usize;
                                if let Some(idx) =
                                    widgets::segmented(ui, &theme, &density_opts, selected)
                                {
                                    self.cfg.typography.density = idx as u8;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        ui.add_space(4.0 * u);
                        widgets::h_separator(ui, &theme);
                        ui.add_space(4.0 * u);

                        widgets::section_label(ui, &theme, "Source editor");
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Editor size",
                            "Font size of Markdown source",
                            step_w,
                            |ui| {
                                if widgets::stepper(
                                    ui,
                                    &theme,
                                    &mut self.cfg.typography.source_font_size,
                                    11.0,
                                    22.0,
                                    0.5,
                                    "px",
                                ) {
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Word wrap",
                            "Wrap long lines instead of scrolling horizontally",
                            switch_w,
                            |ui| {
                                let mut v = self.cfg.typography.source_wrap;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.cfg.typography.source_wrap = v;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Line numbers",
                            "Show line numbers in the gutter",
                            switch_w,
                            |ui| {
                                let mut v = self.cfg.typography.source_line_numbers;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.cfg.typography.source_line_numbers = v;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Show Markdown markers",
                            "Dim syntax markers in the visual editor",
                            switch_w,
                            |ui| {
                                let mut v = self.cfg.typography.show_markers;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.cfg.typography.show_markers = v;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        ui.add_space(4.0 * u);
                        widgets::h_separator(ui, &theme);
                        ui.add_space(4.0 * u);

                        widgets::section_label(ui, &theme, "Workspace");
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Toolbar",
                            "Show the main toolbar",
                            switch_w,
                            |ui| {
                                let mut v = self.toolbar_visible;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.toolbar_visible = v;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Toolbar at bottom",
                            "Move the toolbar below the document",
                            switch_w,
                            |ui| {
                                let mut v = self.cfg.toolbar_bottom;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.cfg.toolbar_bottom = v;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Status bar",
                            "Show document statistics and hints",
                            switch_w,
                            |ui| {
                                let mut v = self.status_bar_visible;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.status_bar_visible = v;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Sidebar",
                            "Show the outline and find panel",
                            switch_w,
                            |ui| {
                                let mut v = self.sidebar_visible;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.sidebar_visible = v;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Reduce motion",
                            "Turn off switch and drag animations",
                            switch_w,
                            |ui| {
                                let mut v = self.cfg.reduce_motion;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.cfg.reduce_motion = v;
                                    self.last_theme_resolved = None;
                                    self.refresh_theme(ui.ctx());
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        widgets::setting_row(
                            ui,
                            &theme,
                            "Synchronized scrolling",
                            "Keep views aligned while scrolling",
                            switch_w,
                            |ui| {
                                let mut v = self.sync.enabled;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    self.sync.enabled = v;
                                    self.cfg_dirty = true;
                                }
                            },
                        );
                        ui.add_space(2.0 * u);
                        ui.label(
                            RichText::new("Toolbar groups")
                                .font(FontId::new(fonts::fs(11.5), fonts::ui_medium()))
                                .color(p.text_secondary),
                        );
                        let mut groups = [
                            ("File", &mut self.cfg.toolbar_groups.file),
                            ("Edit", &mut self.cfg.toolbar_groups.edit),
                            ("Format", &mut self.cfg.toolbar_groups.format),
                            ("Blocks", &mut self.cfg.toolbar_groups.block),
                            ("Insert", &mut self.cfg.toolbar_groups.insert),
                            ("Workspace", &mut self.cfg.toolbar_groups.workspace),
                        ];
                        for (label, flag) in groups.iter_mut() {
                            widgets::setting_row(ui, &theme, label, "", switch_w, |ui| {
                                let mut v = **flag;
                                if widgets::switch(ui, &theme, v).clicked() {
                                    v = !v;
                                    **flag = v;
                                    self.cfg_dirty = true;
                                }
                            });
                        }
                        ui.add_space(6.0 * u);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0 * u;
                            if widgets::button(
                                ui,
                                &theme,
                                "Reset typography",
                                None,
                                ButtonKind::Ghost,
                            )
                            .clicked()
                            {
                                let defaults = crate::theme::TypographySettings::default();
                                self.cfg.typography = defaults;
                                self.cfg_dirty = true;
                            }
                            if widgets::button(
                                ui,
                                &theme,
                                "Reset workspace",
                                None,
                                ButtonKind::Ghost,
                            )
                            .clicked()
                            {
                                self.reset_layout();
                            }
                        });
                        ui.add_space(12.0 * u);
                    });
            });
        // Respect both the window's own close affordance and the in-panel X
        // button (which sets `settings_open` directly).
        self.settings_open = open && self.settings_open;
    }

    pub fn show_shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.shortcuts_open {
            return;
        }
        let mut open = true;
        let theme = self.theme;
        let p = theme.palette;
        let u = theme.unit();
        let geo = responsive_window(ctx.content_rect().size(), u, 560.0, 640.0, 12.0, 28.0);
        let frame = self.window_frame(geo.margin);
        egui::Window::new("Keyboard shortcuts")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(frame)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(geo.content_w)
            .max_width(geo.content_w)
            .default_height(geo.outer_h)
            .max_height(geo.outer_h)
            .show(ctx, |ui| {
                ui.set_width(geo.content_w);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Keyboard shortcuts")
                            .font(FontId::new(fonts::fs(16.0), fonts::ui_semibold()))
                            .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            &theme,
                            egui_phosphor::regular::X,
                            "Close shortcuts",
                            false,
                            28.0,
                            14.0,
                        )
                        .clicked()
                        {
                            self.shortcuts_open = false;
                        }
                    });
                });
                ui.add_space(8.0 * u);
                let sections: &[(&str, &[(&str, &str)])] = &[
                    ("Files", &[
                        ("New document", "Ctrl+N"),
                        ("Open file", "Ctrl+O"),
                        ("Save", "Ctrl+S"),
                        ("Save as", "Ctrl+Shift+S"),
                        ("Close tab", "Ctrl+W"),
                        ("Next / previous tab", "Ctrl+Tab / Ctrl+Shift+Tab"),
                        ("Quit", "Ctrl+Q"),
                    ]),
                    ("Editing", &[
                        ("Undo / redo", "Ctrl+Z / Ctrl+Y"),
                        ("Bold", "Ctrl+B"),
                        ("Italic", "Ctrl+I"),
                        ("Strikethrough", "Ctrl+Shift+X"),
                        ("Inline code", "Ctrl+E"),
                        ("Link", "Ctrl+K"),
                        ("Headings 1–6 / paragraph", "Ctrl+1…6 / Ctrl+0"),
                    ]),
                    ("Search & view", &[
                        ("Find", "Ctrl+F"),
                        ("Find & replace", "Ctrl+H"),
                        ("Source / visual / preview", "Alt+1 / Alt+2 / Alt+3"),
                        ("Outline", "Alt+4"),
                        ("Toggle sidebar", "Ctrl+\\"),
                        ("Distraction-free", "F11 or Ctrl+Shift+M"),
                        ("Settings", "Ctrl+,"),
                        ("This help", "F1"),
                    ]),
                ];
                egui::ScrollArea::vertical()
                    .id_salt("shortcuts-scroll")
                    .max_height(geo.scroll_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (title, rows) in sections {
                            widgets::section_label(ui, &theme, title);
                            ui.add_space(2.0 * u);
                            for (label, keys) in rows.iter() {
                                let width = ui.available_width();
                                let label_font = FontId::new(fonts::fs(12.5), fonts::ui());
                                let key_font = FontId::new(fonts::fs(11.5), fonts::mono());
                                let label_galley = ui.painter().layout_no_wrap(
                                    (*label).to_string(),
                                    label_font,
                                    p.text_secondary,
                                );
                                let key_galley = ui.painter().layout_no_wrap(
                                    (*keys).to_string(),
                                    key_font,
                                    p.text_tertiary,
                                );
                                let label_w = label_galley.size().x;
                                let label_h = label_galley.size().y;
                                let key_w = key_galley.size().x;
                                let key_h = key_galley.size().y;
                                if shortcut_row_stacked(width, label_w, key_w, u) {
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::new(
                                            width,
                                            label_h + key_h + 10.0 * u,
                                        ),
                                        Sense::hover(),
                                    );
                                    ui.painter().galley(
                                        Pos2::new(rect.left() + 2.0, rect.top() + 2.0 * u),
                                        label_galley,
                                        p.text_secondary,
                                    );
                                    ui.painter().galley(
                                        Pos2::new(
                                            rect.left() + 2.0,
                                            rect.top() + 2.0 * u + label_h + 4.0 * u,
                                        ),
                                        key_galley,
                                        p.text_tertiary,
                                    );
                                } else {
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::new(width, 26.0 * u),
                                        Sense::hover(),
                                    );
                                    ui.painter().galley(
                                        Pos2::new(
                                            rect.left() + 2.0,
                                            rect.center().y - label_h / 2.0,
                                        ),
                                        label_galley,
                                        p.text_secondary,
                                    );
                                    ui.painter().galley(
                                        Pos2::new(
                                            rect.right() - 2.0 - key_w,
                                            rect.center().y - key_h / 2.0,
                                        ),
                                        key_galley,
                                        p.text_tertiary,
                                    );
                                }
                            }
                            ui.add_space(10.0 * u);
                        }
                        ui.label(
                            RichText::new(
                                "On macOS, use ⌘ instead of Ctrl. Shortcuts work while an editor has focus.",
                            )
                            .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                            .color(p.text_tertiary),
                        );
                        ui.add_space(8.0 * u);
                    });
            });
        if !open {
            self.shortcuts_open = false;
        }
    }

    pub fn show_about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let mut open = true;
        let theme = self.theme;
        let p = theme.palette;
        let u = theme.unit();
        let geo = responsive_window(ctx.content_rect().size(), u, 400.0, 640.0, 12.0, 48.0);
        let frame = self.window_frame(geo.margin);
        egui::Window::new("About LiltMD")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(frame)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(geo.content_w)
            .max_width(geo.content_w)
            .default_height(geo.outer_h)
            .max_height(geo.outer_h)
            .show(ctx, |ui| {
                ui.set_width(geo.content_w);
                ui.horizontal(|ui| {
                    widgets::brand_mark(ui, 44.0 * u);
                    ui.add_space(8.0 * u);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        widgets::wordmark(ui, &theme, 22.0);
                        ui.label(
                            RichText::new(format!(
                                "Version {} · native Markdown editor",
                                env!("CARGO_PKG_VERSION")
                            ))
                            .font(FontId::new(fonts::fs(12.0), fonts::ui()))
                            .color(p.text_secondary),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            &theme,
                            egui_phosphor::regular::X,
                            "Close about",
                            false,
                            28.0,
                            14.0,
                        )
                        .clicked()
                        {
                            self.about_open = false;
                        }
                    });
                });
                ui.add_space(10.0 * u);
                egui::ScrollArea::vertical()
                    .id_salt("about-scroll")
                    .max_height(geo.scroll_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("A calm, native place to write Markdown. Three synchronized views (source, visual and preview) over one authoritative, source-preserving document buffer.")
                                .font(FontId::new(fonts::fs(13.5), fonts::family(fonts::DOC_SERIF)))
                                .color(p.text_primary),
                        );
                        ui.add_space(12.0 * u);
                        widgets::h_separator(ui, &theme);
                        ui.add_space(8.0 * u);
                        for (label, value) in [
                            ("Engine", "liltmd-core (ropey, comrak, pulldown-cmark, syntect)".to_string()),
                            ("Interface", "Rust · egui 0.38 · eframe · wgpu".to_string()),
                            ("Docking", "egui_dock".to_string()),
                            (
                                "Preview",
                                "Native renderer with math and Mermaid".to_string(),
                            ),
                            ("Fonts", "Fira Sans · Spectral · IBM Plex Mono (SIL OFL 1.1)".to_string()),
                            ("Document engine", format!("liltmd-core {}", liltmd_core::version())),
                        ] {
                            about_info_row(ui, &theme, label, &value);
                            ui.add_space(2.0 * u);
                        }
                        ui.add_space(8.0 * u);
                        ui.label(
                            RichText::new("Licensed under the MIT License. Third-party licenses are listed in docs/DEPENDENCIES.md.")
                                .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                .color(p.text_tertiary),
                        );
                        ui.add_space(8.0 * u);
                    });
            });
        if !open {
            self.about_open = false;
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct WindowGeometry {
    content_w: f32,
    outer_h: f32,
    margin: f32,
    scroll_h: f32,
}

fn responsive_window(
    viewport: Vec2,
    u: f32,
    base_w: f32,
    max_h_cap: f32,
    top_inset: f32,
    header_units: f32,
) -> WindowGeometry {
    let margin = 16.0 * u;
    let gap = 12.0;
    let max_outer_w = (viewport.x - gap * 2.0).max(240.0);
    let content_w = (base_w * u).min((max_outer_w - margin * 2.0).max(220.0));
    let outer_h = (viewport.y - top_inset - gap).max(180.0).min(max_h_cap * u);
    let header_h = header_units * u;
    let inner_h = (outer_h - margin * 2.0).max(80.0);
    let scroll_h = (inner_h - header_h - 8.0 * u).max(60.0);
    WindowGeometry {
        content_w,
        outer_h,
        margin,
        scroll_h,
    }
}

fn shortcut_row_stacked(width: f32, label_w: f32, keys_w: f32, u: f32) -> bool {
    label_w + keys_w + 16.0 * u > width
}

fn about_info_inline(width: f32, label_w: f32, value_w: f32, u: f32) -> bool {
    label_w + value_w + 12.0 * u <= width
}

fn about_info_row(ui: &mut egui::Ui, theme: &crate::theme::Theme, label: &str, value: &str) {
    let p = &theme.palette;
    let u = theme.unit();
    let width = ui.available_width();
    let label_font = FontId::new(fonts::fs(11.5), fonts::ui_medium());
    let value_font = FontId::new(fonts::fs(11.5), fonts::ui());
    let label_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), label_font, p.text_tertiary);
    let value_galley =
        ui.painter()
            .layout_no_wrap(value.to_string(), value_font.clone(), p.text_secondary);
    let label_w = label_galley.size().x;
    let label_h = label_galley.size().y;
    let value_w = value_galley.size().x;
    let value_h = value_galley.size().y;
    if about_info_inline(width, label_w, value_w, u) {
        let row_h = label_h.max(value_h) + 6.0 * u;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::hover());
        ui.painter().galley(
            Pos2::new(rect.left(), rect.center().y - label_h / 2.0),
            label_galley,
            p.text_tertiary,
        );
        ui.painter().galley(
            Pos2::new(rect.right() - value_w, rect.center().y - value_h / 2.0),
            value_galley,
            p.text_secondary,
        );
    } else {
        let value_wrapped = ui.painter().layout(
            value.to_string(),
            value_font,
            p.text_secondary,
            width.max(80.0),
        );
        let row_h = label_h + 2.0 * u + value_wrapped.size().y + 4.0 * u;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::hover());
        ui.painter().galley(
            Pos2::new(rect.left(), rect.top()),
            label_galley,
            p.text_tertiary,
        );
        ui.painter().galley(
            Pos2::new(rect.left(), rect.top() + label_h + 2.0 * u),
            value_wrapped,
            p.text_secondary,
        );
    }
}

/// One row in the theme-set picker: light and dark preview swatches, name and
/// a check mark for the active family.
fn theme_set_row(
    ui: &mut egui::Ui,
    theme: &crate::theme::Theme,
    label: &str,
    light_bg: Color32,
    light_accent: Color32,
    dark_bg: Color32,
    dark_accent: Color32,
    active: bool,
) -> egui::Response {
    let p = &theme.palette;
    let u = theme.unit();
    let width = ui.available_width().max(120.0 * u);
    let height = 34.0 * u;
    let radius = theme.radius(theme.metrics.radius_md);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            response.enabled(),
            active,
            label,
        )
    });
    let hovered = response.hovered();
    if active {
        ui.painter().rect_filled(rect, radius, p.accent_soft);
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            radius,
            Stroke::new(1.0, p.accent_text),
            StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter().rect_filled(rect, radius, p.bg_hover);
    }
    widgets::focus_ring(ui, theme, rect, response.has_focus());
    // Swatches: light card then dark card, each with an accent dot.
    let sw = 17.0 * u;
    let sx = rect.left() + 8.0 * u;
    let sy = rect.center().y - sw / 2.0;
    for (i, (bg, accent)) in [(light_bg, light_accent), (dark_bg, dark_accent)]
        .into_iter()
        .enumerate()
    {
        let r = Rect::from_min_size(
            Pos2::new(sx + i as f32 * (sw + 3.0 * u), sy),
            Vec2::splat(sw),
        );
        let swatch_radius = theme.radius(theme.metrics.radius_sm);
        ui.painter().rect_filled(r, swatch_radius, bg);
        ui.painter().rect_stroke(
            r.shrink(0.5),
            swatch_radius,
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );
        ui.painter()
            .circle_filled(Pos2::new(r.center().x, r.center().y), 3.2 * u, accent);
    }
    let text_x = sx + sw * 2.0 + 3.0 * u + 10.0 * u;
    let color = if active {
        p.accent_text
    } else if hovered {
        p.text_primary
    } else {
        p.text_secondary
    };
    ui.painter().text(
        Pos2::new(text_x, rect.center().y),
        Align2::LEFT_CENTER,
        widgets::truncate(label, 22),
        FontId::new(
            fonts::fs(12.5),
            if active {
                fonts::ui_semibold()
            } else {
                fonts::ui_medium()
            },
        ),
        color,
    );
    if active {
        ui.painter().text(
            Pos2::new(rect.right() - 12.0 * u, rect.center().y),
            Align2::RIGHT_CENTER,
            egui_phosphor::regular::CHECK,
            widgets::phosphor(14.0),
            p.accent_text,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl LiltMdApp {
    fn save_current_theme_as_file(&mut self, ctx: &egui::Context) {
        let dark = self.theme.is_dark();
        let label = crate::themes::family_label(&self.cfg.theme_family, &self.custom_themes);
        let base_name = format!(
            "{}-{}",
            label.to_lowercase().replace(' ', "-"),
            if dark { "dark" } else { "light" }
        );
        let spec = crate::themes::spec_from_palette(&base_name, dark, &self.theme.palette);
        let dir = self.paths.themes_dir.clone();
        match crate::themes::save_theme_file(&dir, &base_name, &spec) {
            Ok(path) => {
                self.reload_custom_themes(ctx);
                self.toast(
                    crate::app::ToastKind::Success,
                    format!("Saved theme file: {}", path.display()),
                );
            }
            Err(err) => self.toast(
                crate::app::ToastKind::Error,
                format!("Could not save theme file: {err}"),
            ),
        }
    }

    fn open_themes_folder(&mut self) {
        let dir = self.paths.themes_dir.clone();
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.toast(
                crate::app::ToastKind::Error,
                format!("Could not create themes folder: {err}"),
            );
            return;
        }
        let result = {
            #[cfg(target_os = "windows")]
            {
                std::process::Command::new("explorer").arg(&dir).spawn()
            }
            #[cfg(target_os = "macos")]
            {
                std::process::Command::new("open").arg(&dir).spawn()
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                std::process::Command::new("xdg-open").arg(&dir).spawn()
            }
            #[cfg(not(any(target_os = "windows", target_os = "macos", unix)))]
            {
                Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    "unsupported platform",
                ))
            }
        };
        match result {
            Ok(_) => self.toast(
                crate::app::ToastKind::Info,
                format!("Themes folder: {}", dir.display()),
            ),
            Err(err) => self.toast(
                crate::app::ToastKind::Error,
                format!("Could not open themes folder: {err}"),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_and_shortcuts_fit_small_windows_at_large_scale() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(680., 460.));
        for settings in [true, false] {
            let ctx = egui::Context::default();
            let dir = tempfile::tempdir().unwrap();
            let mut app = crate::app::screenshot_app(&ctx, dir.path());
            app.theme = crate::theme::Theme::with_scale(crate::theme::ResolvedTheme::Light, 1.3);
            app.settings_open = settings;
            app.shortcuts_open = !settings;
            let mut draw = || {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |_| {
                    app.show_settings_window(&ctx);
                    app.show_shortcuts_window(&ctx);
                });
                output.textures_delta.clear();
                output
            };
            draw(); // egui measures floating windows before painting them.
            let output = draw();
            let bounds = |label: &str| {
                let rect = crate::app::painted_text(&output)
                    .find(|t| t.galley.text() == label)
                    .unwrap_or_else(|| panic!("missing {label}"))
                    .visual_bounding_rect();
                assert!(screen.contains_rect(rect), "{label}: {rect:?}");
                rect
            };
            if settings {
                let title = bounds("Settings");
                assert!(title.top() >= app.theme.tab_height());
                assert!(bounds("Theme set").top() > title.bottom());
            } else {
                assert!(!bounds("New document").intersects(bounds("Ctrl+N")));
            }
        }
    }

    #[test]
    fn about_info_row_stacks_instead_of_overlapping() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = crate::theme::Theme::new(crate::theme::ResolvedTheme::Light);
        let value = "A long value for a narrow About window";
        for (width, stacked) in [(400., false), (160., true)] {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                about_info_row(ui, &theme, "Label", value);
            });
            output.textures_delta.clear();
            let bounds = |label: &str| {
                crate::app::painted_text(&output)
                    .find(|t| t.galley.text() == label)
                    .unwrap()
                    .visual_bounding_rect()
            };
            let (label, value) = (bounds("Label"), bounds(value));
            assert!(!label.intersects(value));
            assert_eq!(value.top() >= label.bottom(), stacked);
        }
    }
}
