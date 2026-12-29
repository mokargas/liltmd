//! Settings, keyboard shortcuts and about windows.

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Pos2, Rect, RichText, Sense, Stroke, StrokeKind,
    UiBuilder, Vec2,
};

use crate::app::LiltMdApp;
use crate::fonts;
use crate::theme::{DocFont, Theme, ThemeMode};
use crate::updates;
use crate::widgets::{self, ButtonKind};

const DIALOG_MARGIN: f32 = 22.0;
const DIALOG_EDGE_GAP: f32 = 12.0;
const DIALOG_ITEM_GAP: f32 = 6.0;
const DIALOG_RULE_GAP: f32 = 8.0;

const SETTINGS_BASE_W: f32 = 760.0;
const SETTINGS_MAX_H: f32 = 660.0;
const SETTINGS_SIDEBAR_W: f32 = 176.0;
const SETTINGS_PANE_GAP: f32 = 18.0;
const SETTINGS_MIN_SIDEBAR_W: f32 = 520.0;
const SETTINGS_MIN_SIDEBAR_H: f32 = 470.0;
const SETTINGS_CONTENT_PAD_X: f32 = 16.0;
const SETTINGS_CONTENT_PAD_Y: f32 = 4.0;
const SETTINGS_COMPACT_MARGIN: f32 = 16.0;
const SETTINGS_COMPACT_RULE_GAP: f32 = 4.0;
const SETTINGS_COMPACT_PAD_X: f32 = 12.0;
const SETTINGS_COMPACT_PAD_Y: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
enum SettingsCategory {
    #[default]
    Appearance,
    Typography,
    Editor,
    Workspace,
    Accessibility,
    Updates,
}

impl SettingsCategory {
    const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Typography,
        Self::Editor,
        Self::Workspace,
        Self::Accessibility,
        Self::Updates,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Appearance => "Appearance",
            Self::Typography => "Typography",
            Self::Editor => "Editor",
            Self::Workspace => "Workspace",
            Self::Accessibility => "Accessibility",
            Self::Updates => "Updates",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Appearance => egui_phosphor::regular::PALETTE,
            Self::Typography => egui_phosphor::regular::TEXT_AA,
            Self::Editor => egui_phosphor::regular::CODE,
            Self::Workspace => egui_phosphor::regular::LAYOUT,
            Self::Accessibility => egui_phosphor::regular::WHEELCHAIR,
            Self::Updates => egui_phosphor::regular::ARROWS_CLOCKWISE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsReset {
    Typography,
    Workspace,
}

#[derive(Debug, Clone, Default)]
struct SettingsUiState {
    category: SettingsCategory,
    focus_requested: bool,
    pending_reset: Option<SettingsReset>,
    focus_reset_cancel: bool,
}

fn settings_state_id() -> egui::Id {
    egui::Id::new("liltmd-settings-ui")
}

fn settings_modal_id() -> egui::Id {
    egui::Id::new("liltmd-settings-modal")
}

fn load_settings_state(ctx: &egui::Context) -> SettingsUiState {
    ctx.data(|d| {
        d.get_temp::<SettingsUiState>(settings_state_id())
            .unwrap_or_default()
    })
}

fn store_settings_state(ctx: &egui::Context, state: SettingsUiState) {
    ctx.data_mut(|d| d.insert_temp(settings_state_id(), state));
}

fn clear_settings_state(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove_temp::<SettingsUiState>(settings_state_id());
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsLayout {
    Sidebar,
    TopSelector,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct SettingsGeometry {
    layout: SettingsLayout,
    content_w: f32,
    margin: f32,
    header_h: f32,
    footer_h: f32,
    rule_h: f32,
    body_h: f32,
    sidebar_w: f32,
    pane_gap: f32,
    pad_x: f32,
    pad_y: f32,
}

fn settings_geometry(viewport: Vec2, theme: &Theme) -> SettingsGeometry {
    let u = theme.unit();
    let gap = DIALOG_EDGE_GAP * u;
    let standard_margin = DIALOG_MARGIN * u;
    let standard_content_w =
        (SETTINGS_BASE_W * u).min((viewport.x - gap * 2.0 - standard_margin * 2.0).max(220.0));
    let standard_outer_h = (SETTINGS_MAX_H * u).min((viewport.y - gap * 2.0).max(180.0));
    let standard_inner_h = (standard_outer_h - standard_margin * 2.0).max(80.0);
    let compact = standard_content_w < SETTINGS_MIN_SIDEBAR_W * u
        || standard_inner_h < SETTINGS_MIN_SIDEBAR_H * u;
    let margin = if compact {
        SETTINGS_COMPACT_MARGIN * u
    } else {
        standard_margin
    };
    let rule_gap = if compact {
        SETTINGS_COMPACT_RULE_GAP
    } else {
        DIALOG_RULE_GAP
    };
    let rule_h = (rule_gap * 2.0) * u + 1.0;
    let content_w = (SETTINGS_BASE_W * u).min((viewport.x - gap * 2.0 - margin * 2.0).max(220.0));
    let outer_h = (SETTINGS_MAX_H * u).min((viewport.y - gap * 2.0).max(180.0));
    let inner_h = (outer_h - margin * 2.0).max(80.0);
    let header_h = if compact {
        28.0 * u
    } else {
        theme.control_height()
    };
    let footer_h = theme.control_height();
    let body_h = (inner_h - header_h - footer_h - rule_h * 2.0).max(60.0);
    let sidebar_w = (SETTINGS_SIDEBAR_W * u).min((content_w - 140.0 * u).max(100.0 * u));
    let layout = if compact {
        SettingsLayout::TopSelector
    } else {
        SettingsLayout::Sidebar
    };
    SettingsGeometry {
        layout,
        content_w,
        margin,
        header_h,
        footer_h,
        rule_h,
        body_h,
        sidebar_w,
        pane_gap: SETTINGS_PANE_GAP * u,
        pad_x: if compact {
            SETTINGS_COMPACT_PAD_X * u
        } else {
            SETTINGS_CONTENT_PAD_X * u
        },
        pad_y: if compact {
            SETTINGS_COMPACT_PAD_Y * u
        } else {
            SETTINGS_CONTENT_PAD_Y * u
        },
    }
}

fn settings_rule(ui: &mut egui::Ui, theme: &Theme, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let y = (rect.center().y - 0.5).round() + 0.5;
    ui.painter().line_segment(
        [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
        Stroke::new(1.0, theme.palette.border_subtle),
    );
}

fn settings_category_heading(ui: &mut egui::Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(fonts::fs(15.5), fonts::ui_semibold()))
            .color(theme.palette.text_primary),
    );
}

fn settings_nav_row(
    ui: &mut egui::Ui,
    theme: &Theme,
    category: SettingsCategory,
    active: bool,
) -> egui::Response {
    let p = &theme.palette;
    let u = theme.unit();
    let width = ui.available_width().max(80.0 * u);
    let height = theme.control_height();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            response.enabled(),
            active,
            category.label(),
        )
    });
    let hovered = response.hovered();
    let radius = theme.radius(theme.metrics.radius_md);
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
    let fg = if active {
        p.accent_text
    } else if hovered {
        p.text_primary
    } else {
        p.text_secondary
    };
    ui.painter().text(
        Pos2::new(rect.left() + 21.0 * u, rect.center().y),
        Align2::CENTER_CENTER,
        category.icon(),
        widgets::phosphor(15.5),
        fg,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 36.0 * u, rect.center().y),
        Align2::LEFT_CENTER,
        category.label(),
        FontId::new(
            fonts::fs(12.5),
            if active {
                fonts::ui_semibold()
            } else {
                fonts::ui_medium()
            },
        ),
        fg,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn settings_selector_chip(
    ui: &mut egui::Ui,
    theme: &Theme,
    category: SettingsCategory,
    active: bool,
) -> egui::Response {
    let p = &theme.palette;
    let u = theme.unit();
    let galley = ui.painter().layout_no_wrap(
        category.label().to_owned(),
        FontId::new(
            fonts::fs(12.5),
            if active {
                fonts::ui_semibold()
            } else {
                fonts::ui_medium()
            },
        ),
        Color32::PLACEHOLDER,
    );
    let width = galley.size().x + 17.0 * u + 22.0 * u;
    let height = 28.0 * u;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::RadioButton,
            response.enabled(),
            active,
            category.label(),
        )
    });
    let hovered = response.hovered();
    let radius = theme.radius(theme.metrics.radius_md);
    let (bg, border) = if active {
        (p.accent_soft, p.accent_text)
    } else if hovered {
        (p.bg_hover, p.border_strong)
    } else {
        (p.bg_elevated, p.border_strong)
    };
    ui.painter().rect_filled(rect, radius, bg);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        radius,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    widgets::focus_ring(ui, theme, rect, response.has_focus());
    let fg = if active {
        p.accent_text
    } else if hovered {
        p.text_primary
    } else {
        p.text_secondary
    };
    let mut x = rect.left() + 10.0 * u;
    ui.painter().text(
        Pos2::new(x + 7.0 * u, rect.center().y),
        Align2::CENTER_CENTER,
        category.icon(),
        widgets::phosphor(13.5),
        fg,
    );
    x += 17.0 * u;
    ui.painter().galley(
        Pos2::new(x, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn settings_sidebar(
    ui: &mut egui::Ui,
    theme: &Theme,
    geo: &SettingsGeometry,
    body_rect: Rect,
    selected: SettingsCategory,
) -> (Option<SettingsCategory>, Option<egui::Id>) {
    let p = &theme.palette;
    let u = theme.unit();
    let sidebar_rect =
        Rect::from_min_size(body_rect.min, Vec2::new(geo.sidebar_w, body_rect.height()));
    let radius = theme.radius(theme.metrics.radius_md);
    ui.painter().rect_filled(sidebar_rect, radius, p.bg_panel);
    ui.painter().rect_stroke(
        sidebar_rect.shrink(0.5),
        radius,
        Stroke::new(1.0, p.border_subtle),
        StrokeKind::Inside,
    );
    let inner = Rect::from_min_size(
        sidebar_rect.min + Vec2::new(8.0 * u, 10.0 * u),
        Vec2::new(
            (sidebar_rect.width() - 16.0 * u).max(20.0),
            (sidebar_rect.height() - 20.0 * u).max(20.0),
        ),
    );
    let mut chosen = None;
    let mut active_id = None;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_width(inner.width());
            ui.spacing_mut().item_spacing.y = 4.0 * u;
            for category in SettingsCategory::ALL {
                let response = settings_nav_row(ui, theme, category, category == selected);
                if category == selected {
                    active_id = Some(response.id);
                }
                if response.clicked() && category != selected {
                    chosen = Some(category);
                }
            }
        },
    );
    (chosen, active_id)
}

fn settings_scroll<R>(
    ui: &mut egui::Ui,
    theme: &Theme,
    rect: Rect,
    id_salt: (&'static str, SettingsCategory, u8),
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let rect = Rect::from_min_size(
        rect.min,
        Vec2::new(rect.width().max(20.0), rect.height().max(20.0)),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_width(rect.width());
            egui::ScrollArea::vertical()
                .id_salt(id_salt)
                .max_height(rect.height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0 * theme.unit();
                    add(ui)
                })
                .inner
        },
    )
    .inner
}

fn update_feedback_is_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    ["could not", "failed", "error", "unable"]
        .iter()
        .any(|needle| lower.contains(needle))
}

fn last_checked_text(last_checked: Option<u64>) -> String {
    let last = match last_checked.map(|t| updates::now().saturating_sub(t)) {
        None => "never".into(),
        Some(0..60) => "just now".into(),
        Some(s @ 60..3600) => format!("{} min ago", s / 60),
        Some(s @ 3600..86400) => format!("{} h ago", s / 3600),
        Some(86400..172800) => "yesterday".into(),
        Some(s) => format!("{} days ago", s / 86400),
    };
    format!("Last successful check: {last}")
}

fn settings_reset_control(
    ui: &mut egui::Ui,
    theme: &Theme,
    state: &mut SettingsUiState,
    reset: SettingsReset,
    trigger: &str,
    title: &str,
    detail: &str,
    cancel_label: &str,
    confirm_label: &str,
) -> bool {
    let p = &theme.palette;
    let u = theme.unit();
    if state.pending_reset == Some(reset) {
        let width = ui.available_width();
        let mut cancel = false;
        let mut confirm = false;
        egui::Frame::new()
            .fill(p.bg_subtle)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(theme.radius(theme.metrics.radius_md))
            .inner_margin((10.0 * u) as i8)
            .show(ui, |ui| {
                ui.set_width((width - 20.0 * u).max(80.0));
                ui.spacing_mut().item_spacing.y = 5.0 * u;
                ui.label(
                    RichText::new(title)
                        .font(FontId::new(fonts::fs(12.5), fonts::ui_semibold()))
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new(detail)
                        .font(FontId::new(fonts::fs(11.5), fonts::ui()))
                        .color(p.text_secondary),
                );
                ui.add_space(2.0 * u);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0 * u;
                    let cancel_response =
                        widgets::button(ui, theme, cancel_label, None, ButtonKind::Ghost);
                    if state.focus_reset_cancel {
                        cancel_response.request_focus();
                        ui.scroll_to_rect(cancel_response.rect.expand(4.0 * u), None);
                        state.focus_reset_cancel = false;
                    }
                    if cancel_response.clicked() {
                        cancel = true;
                    }
                    if widgets::button(ui, theme, confirm_label, None, ButtonKind::Danger).clicked()
                    {
                        confirm = true;
                    }
                });
            });
        if cancel || confirm {
            state.pending_reset = None;
            state.focus_reset_cancel = false;
        }
        confirm
    } else {
        if widgets::button(ui, theme, trigger, None, ButtonKind::Ghost).clicked() {
            state.pending_reset = Some(reset);
            state.focus_reset_cancel = true;
        }
        false
    }
}

impl LiltMdApp {
    pub fn show_settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            // External closes (gear, Ctrl+, update details) do not pass through
            // the modal close path; clear their stored state once, not every
            // closed frame.
            if ctx.data(|d| d.get_temp::<SettingsUiState>(settings_state_id()).is_some()) {
                clear_settings_state(ctx);
            }
            return;
        }
        if self.update_open {
            self.settings_open = false;
            clear_settings_state(ctx);
            return;
        }
        let theme = self.theme;
        let p = theme.palette;
        let u = theme.unit();
        let geo = settings_geometry(ctx.content_rect().size(), &theme);
        let mut state = load_settings_state(ctx);
        let mut close_requested = false;
        let modal = egui::Modal::new(settings_modal_id())
            .frame(widgets::dialog_frame(&theme, geo.margin))
            .backdrop_color(p.overlay)
            .show(ctx, |ui| {
                ui.set_width(geo.content_w);
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.allocate_ui_with_layout(
                    Vec2::new(geo.content_w, geo.header_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_width(geo.content_w);
                        widgets::dialog_title(ui, &theme, "Settings");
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
                                close_requested = true;
                            }
                        });
                    },
                );
                settings_rule(ui, &theme, geo.content_w, geo.rule_h);
                let (body_rect, _) =
                    ui.allocate_exact_size(Vec2::new(geo.content_w, geo.body_h), Sense::hover());
                let pad_x = geo.pad_x;
                let pad_y = geo.pad_y;
                match geo.layout {
                    SettingsLayout::Sidebar => {
                        let (chosen, active_id) =
                            settings_sidebar(ui, &theme, &geo, body_rect, state.category);
                        if let Some(category) = chosen {
                            state.category = category;
                            state.pending_reset = None;
                            state.focus_reset_cancel = false;
                        }
                        if !state.focus_requested {
                            if let Some(id) = active_id {
                                ui.ctx().memory_mut(|m| m.request_focus(id));
                                state.focus_requested = true;
                            }
                        }
                        let content_pane = Rect::from_min_max(
                            Pos2::new(
                                body_rect.left() + geo.sidebar_w + geo.pane_gap,
                                body_rect.top(),
                            ),
                            body_rect.max,
                        );
                        let content_rect = Rect::from_min_size(
                            content_pane.min + Vec2::new(pad_x, pad_y),
                            Vec2::new(
                                (content_pane.width() - pad_x * 2.0).max(20.0),
                                (content_pane.height() - pad_y * 2.0).max(20.0),
                            ),
                        );
                        settings_scroll(
                            ui,
                            &theme,
                            content_rect,
                            ("settings-content", state.category, 0),
                            |ui| {
                                settings_category_heading(ui, &theme, state.category.label());
                                ui.add_space(2.0 * u);
                                self.settings_category_content(
                                    ui,
                                    &theme,
                                    state.category,
                                    &mut state,
                                );
                            },
                        );
                    }
                    SettingsLayout::TopSelector => {
                        let inner = Rect::from_min_size(
                            body_rect.min + Vec2::new(pad_x, pad_y),
                            Vec2::new(
                                (body_rect.width() - pad_x * 2.0).max(20.0),
                                (body_rect.height() - pad_y * 2.0).max(20.0),
                            ),
                        );
                        ui.scope_builder(
                            UiBuilder::new()
                                .max_rect(inner)
                                .layout(Layout::top_down(Align::Min)),
                            |ui| {
                                ui.set_width(inner.width());
                                let mut chosen = None;
                                let mut active_id = None;
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(6.0 * u, 6.0 * u);
                                    for category in SettingsCategory::ALL {
                                        let response = settings_selector_chip(
                                            ui,
                                            &theme,
                                            category,
                                            category == state.category,
                                        );
                                        if category == state.category {
                                            active_id = Some(response.id);
                                        }
                                        if response.clicked() && category != state.category {
                                            chosen = Some(category);
                                        }
                                    }
                                });
                                if let Some(category) = chosen {
                                    state.category = category;
                                    state.pending_reset = None;
                                    state.focus_reset_cancel = false;
                                }
                                if !state.focus_requested {
                                    if let Some(id) = active_id {
                                        ui.ctx().memory_mut(|m| m.request_focus(id));
                                        state.focus_requested = true;
                                    }
                                }
                                ui.add_space(3.0 * u);
                                widgets::h_separator(ui, &theme);
                                ui.add_space(3.0 * u);
                                let top = ui.cursor().top();
                                let content_rect =
                                    Rect::from_min_max(Pos2::new(inner.left(), top), inner.max);
                                settings_scroll(
                                    ui,
                                    &theme,
                                    content_rect,
                                    ("settings-content", state.category, 1),
                                    |ui| {
                                        self.settings_category_content(
                                            ui,
                                            &theme,
                                            state.category,
                                            &mut state,
                                        );
                                    },
                                );
                            },
                        );
                    }
                }
                settings_rule(ui, &theme, geo.content_w, geo.rule_h);
                ui.allocate_ui_with_layout(
                    Vec2::new(geo.content_w, geo.footer_h),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_width(geo.content_w);
                        ui.label(
                            RichText::new(concat!("LiltMD v", env!("CARGO_PKG_VERSION")))
                                .font(FontId::new(fonts::fs(11.5), fonts::ui()))
                                .color(p.text_tertiary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if widgets::button(ui, &theme, "About LiltMD", None, ButtonKind::Ghost)
                                .clicked()
                            {
                                self.about_open = true;
                            }
                        });
                    },
                );
            });
        if modal.should_close() || close_requested || self.update_open || !self.settings_open {
            self.settings_open = false;
            clear_settings_state(ctx);
        } else {
            store_settings_state(ctx, state);
        }
    }

    fn settings_category_content(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        category: SettingsCategory,
        state: &mut SettingsUiState,
    ) {
        match category {
            SettingsCategory::Appearance => self.settings_appearance_content(ui, theme),
            SettingsCategory::Typography => self.settings_typography_content(ui, theme, state),
            SettingsCategory::Editor => self.settings_editor_content(ui, theme),
            SettingsCategory::Workspace => self.settings_workspace_content(ui, theme, state),
            SettingsCategory::Accessibility => self.settings_accessibility_content(ui, theme),
            SettingsCategory::Updates => self.settings_updates_content(ui, theme),
        }
    }

    fn settings_appearance_content(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        let u = theme.unit();
        let step_w = widgets::stepper_width(theme);
        let theme_modes = ["System", "Light", "Dark"];
        let theme_modes_w = widgets::segmented_width(ui, theme, &theme_modes);
        widgets::setting_row(
            ui,
            theme,
            "Theme mode",
            "Follow the system or force light or dark",
            theme_modes_w,
            |ui| {
                let selected = match self.cfg.theme {
                    ThemeMode::System => 0,
                    ThemeMode::Light => 1,
                    ThemeMode::Dark => 2,
                };
                if let Some(idx) = widgets::segmented(ui, theme, &theme_modes, selected) {
                    let mode = match idx {
                        0 => ThemeMode::System,
                        1 => ThemeMode::Light,
                        _ => ThemeMode::Dark,
                    };
                    self.set_theme_mode(mode, ui.ctx());
                }
            },
        );
        let choices = [
            (fonts::UiFont::Geist, "Geist"),
            (fonts::UiFont::SourceSans3, "Source Sans 3"),
            (fonts::UiFont::FiraSans, "Fira Sans"),
        ];
        let faces = choices.map(|(_, label)| label);
        let faces_w = widgets::segmented_width(ui, theme, &faces);
        widgets::setting_row(
            ui,
            theme,
            "Interface font",
            "Menus, buttons and panels",
            faces_w,
            |ui| {
                let selected = choices
                    .iter()
                    .position(|&(font, _)| font == self.cfg.ui_font)
                    .unwrap_or_default();
                if let Some(idx) = widgets::segmented(ui, theme, &faces, selected) {
                    self.cfg.ui_font = choices[idx].0;
                    fonts::install_with_ui_font(ui.ctx(), self.cfg.ui_font);
                    self.cfg_dirty = true;
                    ui.ctx().request_repaint();
                }
            },
        );
        widgets::setting_row(
            ui,
            theme,
            "Interface scale",
            "Scale text, icons and controls",
            step_w,
            |ui| {
                let mut percent = (self.cfg.typography.ui_scale * 100.0).round();
                if widgets::stepper(ui, theme, &mut percent, 80.0, 130.0, 5.0, "%") {
                    self.set_ui_scale(percent / 100.0, ui.ctx());
                }
            },
        );
        let density_options = ["Compact", "Regular", "Roomy"];
        let density_w = widgets::segmented_width(ui, theme, &density_options);
        widgets::setting_row(
            ui,
            theme,
            "Interface density",
            "Spacing inside toolbars, menus and panels",
            density_w,
            |ui| {
                let selected = self.cfg.toolbar_density.min(2) as usize;
                if let Some(idx) = widgets::segmented(ui, theme, &density_options, selected) {
                    self.set_toolbar_density(idx as u8, ui.ctx());
                }
            },
        );
        ui.add_space(4.0 * u);
        dialog_subheading(ui, theme, "Theme set");
        ui.add_space(2.0 * u);
        let families = crate::themes::family_list(&self.custom_themes);
        let mut pick: Option<String> = None;
        for (id, label) in &families {
            let active = self.cfg.theme_family == *id;
            let (lb, la, db, da) = crate::themes::family_swatches(id, &self.custom_themes);
            if theme_set_row(ui, theme, label, lb, la, db, da, active).clicked() {
                pick = Some(id.clone());
            }
        }
        if let Some(id) = pick {
            self.set_theme_family(&id, ui.ctx());
        }
        ui.add_space(2.0 * u);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0 * u;
            if widgets::button(ui, theme, "Reload theme files", None, ButtonKind::Ghost)
                .on_hover_text("Read theme files from the themes folder again")
                .clicked()
            {
                self.reload_custom_themes(ui.ctx());
                let n = self.custom_themes.len();
                self.toast(
                    crate::app::ToastKind::Info,
                    format!("Loaded {n} custom theme{}", if n == 1 { "" } else { "s" }),
                );
            }
            if widgets::button(
                ui,
                theme,
                "Save current as theme file",
                None,
                ButtonKind::Ghost,
            )
            .on_hover_text("Save the current colours as a theme file you can edit")
            .clicked()
            {
                self.save_current_theme_as_file(ui.ctx());
            }
            if widgets::button(ui, theme, "Open themes folder", None, ButtonKind::Ghost)
                .on_hover_text("Show the themes folder in your file manager")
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
                "Custom themes are JSON files in the themes folder. Save the current colours as a template, edit that file, then reload.",
            )
            .font(FontId::new(fonts::fs(11.0), fonts::ui()))
            .color(p.text_tertiary),
        );
    }

    fn settings_typography_content(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        state: &mut SettingsUiState,
    ) {
        let u = theme.unit();
        let step_w = widgets::stepper_width(theme);
        let typefaces = DocFont::all();
        let font_options = typefaces.map(DocFont::label);
        let font_w = widgets::segmented_width(ui, theme, &font_options);
        widgets::setting_row(
            ui,
            theme,
            "Body typeface",
            "Text in Visual and Preview",
            font_w,
            |ui| {
                let selected = typefaces
                    .iter()
                    .position(|&font| font == self.cfg.typography.doc_font)
                    .unwrap();
                if let Some(idx) = widgets::segmented(ui, theme, &font_options, selected) {
                    self.cfg.typography.doc_font = typefaces[idx];
                    self.cfg_dirty = true;
                }
            },
        );
        widgets::setting_row(
            ui,
            theme,
            "Document size",
            "Base font size in pixels",
            step_w,
            |ui| {
                if widgets::stepper(
                    ui,
                    theme,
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
            theme,
            "Reading width",
            "Maximum width of the document column",
            step_w,
            |ui| {
                if widgets::stepper(
                    ui,
                    theme,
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
        let density_opts_w = widgets::segmented_width(ui, theme, &density_opts);
        widgets::setting_row(
            ui,
            theme,
            "Document density",
            "Spacing between blocks and lines",
            density_opts_w,
            |ui| {
                let selected = self.cfg.typography.density.min(2) as usize;
                if let Some(idx) = widgets::segmented(ui, theme, &density_opts, selected) {
                    self.cfg.typography.density = idx as u8;
                    self.cfg_dirty = true;
                }
            },
        );
        ui.add_space(4.0 * u);
        if settings_reset_control(
            ui,
            theme,
            state,
            SettingsReset::Typography,
            "Reset typography…",
            "Reset typography to defaults?",
            "This resets document and source text settings, including the interface scale.",
            "Cancel",
            "Reset typography",
        ) {
            let defaults = crate::theme::TypographySettings::default();
            let scale_changed =
                (self.cfg.typography.ui_scale - defaults.ui_scale).abs() > f32::EPSILON;
            self.cfg.typography = defaults;
            if scale_changed {
                self.last_theme_resolved = None;
                self.refresh_theme(ui.ctx());
            }
            self.cfg_dirty = true;
        }
    }

    fn settings_editor_content(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let u = theme.unit();
        let step_w = widgets::stepper_width(theme);
        let switch_w = widgets::switch_width(theme);
        dialog_subheading(ui, theme, "Source editor");
        ui.add_space(2.0 * u);
        widgets::setting_row(
            ui,
            theme,
            "Editor size",
            "Font size of Markdown source",
            step_w,
            |ui| {
                if widgets::stepper(
                    ui,
                    theme,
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
            theme,
            "Word wrap",
            "Wrap long lines instead of scrolling sideways",
            switch_w,
            |ui| {
                let mut v = self.cfg.typography.source_wrap;
                if widgets::switch(ui, theme, v, "Word wrap").clicked() {
                    v = !v;
                    self.cfg.typography.source_wrap = v;
                    self.cfg_dirty = true;
                }
            },
        );
        widgets::setting_row(
            ui,
            theme,
            "Line numbers",
            "Show line numbers in the gutter",
            switch_w,
            |ui| {
                let mut v = self.cfg.typography.source_line_numbers;
                if widgets::switch(ui, theme, v, "Line numbers").clicked() {
                    v = !v;
                    self.cfg.typography.source_line_numbers = v;
                    self.cfg_dirty = true;
                }
            },
        );
        ui.add_space(4.0 * u);
        dialog_subheading(ui, theme, "Visual editor");
        ui.add_space(2.0 * u);
        widgets::setting_row(
            ui,
            theme,
            "Show Markdown markers",
            "Dim syntax markers while editing in Visual",
            switch_w,
            |ui| {
                let mut v = self.cfg.typography.show_markers;
                if widgets::switch(ui, theme, v, "Show Markdown markers")
                    .on_hover_text("Dim syntax markers while editing in Visual")
                    .clicked()
                {
                    v = !v;
                    self.cfg.typography.show_markers = v;
                    self.cfg_dirty = true;
                }
            },
        );
    }

    fn settings_workspace_content(
        &mut self,
        ui: &mut egui::Ui,
        theme: &Theme,
        state: &mut SettingsUiState,
    ) {
        let u = theme.unit();
        let switch_w = widgets::switch_width(theme);
        widgets::setting_row(
            ui,
            theme,
            "Toolbar",
            "Show the main toolbar",
            switch_w,
            |ui| {
                let mut v = self.toolbar_visible;
                if widgets::switch(ui, theme, v, "Toolbar").clicked() {
                    v = !v;
                    self.toolbar_visible = v;
                    self.cfg_dirty = true;
                }
            },
        );
        widgets::setting_row(
            ui,
            theme,
            "Toolbar at bottom",
            "Move the toolbar below the document",
            switch_w,
            |ui| {
                let mut v = self.cfg.toolbar_bottom;
                if widgets::switch(ui, theme, v, "Toolbar at bottom").clicked() {
                    v = !v;
                    self.cfg.toolbar_bottom = v;
                    self.cfg_dirty = true;
                }
            },
        );
        widgets::setting_row(
            ui,
            theme,
            "Status bar",
            "Show document statistics and hints",
            switch_w,
            |ui| {
                let mut v = self.status_bar_visible;
                if widgets::switch(ui, theme, v, "Status bar").clicked() {
                    v = !v;
                    self.status_bar_visible = v;
                    self.cfg_dirty = true;
                }
            },
        );
        widgets::setting_row(
            ui,
            theme,
            "Sidebar",
            "Show the outline and find panel",
            switch_w,
            |ui| {
                let mut v = self.sidebar_visible;
                if widgets::switch(ui, theme, v, "Sidebar").clicked() {
                    v = !v;
                    self.sidebar_visible = v;
                    self.cfg_dirty = true;
                }
            },
        );
        widgets::setting_row(
            ui,
            theme,
            "Synchronized scrolling",
            "Keep views aligned while scrolling",
            switch_w,
            |ui| {
                let mut v = self.sync.enabled;
                if widgets::switch(ui, theme, v, "Synchronized scrolling").clicked() {
                    v = !v;
                    self.sync.enabled = v;
                    self.cfg_dirty = true;
                }
            },
        );
        widgets::setting_row(
            ui,
            theme,
            "Synchronized selection",
            "Highlight selected text in the other views",
            switch_w,
            |ui| {
                let enabled = self.cfg.sync_selection;
                if widgets::switch(ui, theme, enabled, "Synchronized selection").clicked() {
                    self.cfg.sync_selection = !enabled;
                    self.cfg_dirty = true;
                }
            },
        );
        ui.add_space(4.0 * u);
        dialog_subheading(ui, theme, "Toolbar groups");
        let groups = [
            ("File", &mut self.cfg.toolbar_groups.file),
            ("Edit", &mut self.cfg.toolbar_groups.edit),
            ("Format", &mut self.cfg.toolbar_groups.format),
            ("Blocks", &mut self.cfg.toolbar_groups.block),
            ("Insert", &mut self.cfg.toolbar_groups.insert),
            ("Workspace", &mut self.cfg.toolbar_groups.workspace),
        ];
        for (label, flag) in groups {
            widgets::setting_row(ui, theme, label, "", switch_w, |ui| {
                let mut v = *flag;
                if widgets::switch(ui, theme, v, label).clicked() {
                    v = !v;
                    *flag = v;
                    self.cfg_dirty = true;
                }
            });
        }
        ui.add_space(4.0 * u);
        if settings_reset_control(
            ui,
            theme,
            state,
            SettingsReset::Workspace,
            "Reset workspace…",
            "Reset workspace to the default layout?",
            "Toolbar and sidebar visibility return to their defaults and the active pane layout is replaced.",
            "Cancel",
            "Reset workspace",
        ) {
            self.reset_layout();
        }
    }

    fn settings_accessibility_content(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let switch_w = widgets::switch_width(theme);
        widgets::setting_row(
            ui,
            theme,
            "Reduce motion",
            "Turn off switch and drag animations",
            switch_w,
            |ui| {
                let mut v = self.cfg.reduce_motion;
                if widgets::switch(ui, theme, v, "Reduce motion").clicked() {
                    v = !v;
                    self.cfg.reduce_motion = v;
                    self.last_theme_resolved = None;
                    self.refresh_theme(ui.ctx());
                    self.cfg_dirty = true;
                }
            },
        );
    }

    fn settings_updates_content(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        let p = theme.palette;
        let switch_w = widgets::switch_width(theme);
        let automatic = self.cfg.updates.automatic;
        let label = "Automatically check for updates";
        widgets::setting_row(
            ui,
            theme,
            label,
            "Check GitHub on startup, once a day",
            switch_w,
            |ui| {
                if widgets::switch(ui, theme, automatic, label).clicked() {
                    self.cfg.updates.automatic = !automatic;
                    self.cfg_dirty = true;
                }
            },
        );
        ui.label(
            RichText::new(last_checked_text(self.cfg.updates.last_checked))
                .font(FontId::new(fonts::fs(12.0), fonts::ui()))
                .color(p.text_secondary),
        );
        let busy = self.updates.checking();
        let feedback = self.update_feedback.as_deref();
        let failed = feedback.is_some_and(update_feedback_is_error);
        if busy {
            ui.label(
                RichText::new("Checking GitHub for updates…")
                    .font(FontId::new(fonts::fs(12.0), fonts::ui()))
                    .color(p.text_secondary),
            );
        } else if let Some(message) = feedback {
            ui.label(
                RichText::new(message)
                    .font(FontId::new(fonts::fs(12.0), fonts::ui()))
                    .color(if failed { p.danger } else { p.text_secondary }),
            );
        }
        ui.horizontal_wrapped(|ui| {
            if busy {
                ui.add_enabled_ui(false, |ui| {
                    widgets::button(ui, theme, "Check for updates", None, ButtonKind::Secondary);
                });
            } else {
                let text = if failed {
                    "Try again"
                } else {
                    "Check for updates"
                };
                if widgets::button(ui, theme, text, None, ButtonKind::Secondary).clicked() {
                    self.check_for_updates(ui.ctx());
                }
            }
        });
    }
}

const SHORTCUT_SECTIONS: &[(&str, &[(&str, &str)])] = &[
    (
        "Files",
        &[
            ("New document", "Ctrl+N"),
            ("Open file", "Ctrl+O"),
            ("Save", "Ctrl+S"),
            ("Save as", "Ctrl+Shift+S"),
            ("Close tab", "Ctrl+W"),
            ("Next / previous tab", "Ctrl+Tab / Ctrl+Shift+Tab"),
            ("Quit", "Ctrl+Q"),
        ],
    ),
    (
        "Editing",
        &[
            ("Undo / redo", "Ctrl+Z / Ctrl+Y"),
            ("Bold", "Ctrl+B"),
            ("Italic", "Ctrl+I"),
            ("Strikethrough", "Ctrl+Shift+X"),
            ("Inline code", "Ctrl+E"),
            ("Link", "Ctrl+K"),
            ("Headings 1–6 / paragraph", "Ctrl+1…6 / Ctrl+0"),
        ],
    ),
    (
        "Search & view",
        &[
            ("Find", "Ctrl+F"),
            ("Find & replace", "Ctrl+H"),
            ("Source / visual / preview", "Alt+1 / Alt+2 / Alt+3"),
            ("Outline", "Alt+4"),
            ("Toggle sidebar", "Ctrl+\\"),
            ("Distraction-free", "F11 or Ctrl+Shift+M"),
            ("Settings", "Ctrl+,"),
            ("This help", "F1"),
        ],
    ),
];

fn dialog_rule(ui: &mut egui::Ui, theme: &Theme, u: f32) {
    ui.add_space(DIALOG_RULE_GAP * u);
    widgets::h_separator(ui, theme);
    ui.add_space(DIALOG_RULE_GAP * u);
}

fn dialog_subheading(ui: &mut egui::Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(FontId::new(fonts::fs(12.5), fonts::ui_medium()))
            .color(theme.palette.text_primary),
    );
}

impl LiltMdApp {
    pub fn show_shortcuts_window(&mut self, ctx: &egui::Context) {
        if !self.shortcuts_open {
            return;
        }
        let mut open = true;
        let theme = self.theme;
        let p = theme.palette;
        let u = theme.unit();
        let geo = responsive_window(ctx.content_rect().size(), u, 560.0, 640.0, 12.0 * u, 28.0);
        let frame = widgets::dialog_frame(&theme, geo.margin);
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
                ui.spacing_mut().item_spacing.y = DIALOG_ITEM_GAP * u;
                ui.horizontal(|ui| {
                    widgets::dialog_title(ui, &theme, "Keyboard shortcuts");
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
                dialog_rule(ui, &theme, u);
                egui::ScrollArea::vertical()
                    .id_salt("shortcuts-scroll")
                    .max_height(geo.scroll_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0 * u;
                        for (index, (title, rows)) in SHORTCUT_SECTIONS.iter().enumerate() {
                            if index > 0 {
                                dialog_rule(ui, &theme, u);
                            }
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
                                    widgets::localize_shortcuts(ctx, keys).into_owned(),
                                    key_font,
                                    p.text_tertiary,
                                );
                                let label_w = label_galley.size().x;
                                let label_h = label_galley.size().y;
                                let key_w = key_galley.size().x;
                                let key_h = key_galley.size().y;
                                if shortcut_row_stacked(width, label_w, key_w, u) {
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::new(width, label_h + key_h + 10.0 * u),
                                        Sense::hover(),
                                    );
                                    ui.painter().galley(
                                        Pos2::new(rect.left() + 2.0 * u, rect.top() + 2.0 * u),
                                        label_galley,
                                        p.text_secondary,
                                    );
                                    ui.painter().galley(
                                        Pos2::new(
                                            rect.left() + 2.0 * u,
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
                                            rect.left() + 2.0 * u,
                                            rect.center().y - label_h / 2.0,
                                        ),
                                        label_galley,
                                        p.text_secondary,
                                    );
                                    ui.painter().galley(
                                        Pos2::new(
                                            rect.right() - 2.0 * u - key_w,
                                            rect.center().y - key_h / 2.0,
                                        ),
                                        key_galley,
                                        p.text_tertiary,
                                    );
                                }
                            }
                        }
                        ui.add_space(10.0 * u);
                        ui.label(
                            RichText::new("Shortcuts work while an editor has focus.")
                                .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                .color(p.text_tertiary),
                        );
                        ui.add_space(12.0 * u);
                    });
            });
        if !open {
            self.shortcuts_open = false;
        }
    }

    pub fn show_update_window(&mut self, ctx: &egui::Context) {
        if !self.update_open {
            return;
        }
        let Some(release) = &self.cfg.updates.available else {
            self.update_open = false;
            return;
        };
        let theme = self.theme;
        let p = theme.palette;
        let u = theme.unit();
        let geo = responsive_window(ctx.content_rect().size(), u, 440.0, 480.0, 12.0 * u, 56.0);
        let url = format!("{}/releases/tag/v{}", updates::REPO, release.version);
        egui::Window::new("Update available")
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(widgets::dialog_frame(&theme, geo.margin))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(geo.content_w)
            .max_width(geo.content_w)
            .show(ctx, |ui| {
                ui.set_width(geo.content_w);
                ui.spacing_mut().item_spacing.y = DIALOG_ITEM_GAP * u;
                ui.horizontal(|ui| {
                    widgets::dialog_title(ui, &theme, "Update available");
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::icon_button_sized(
                            ui,
                            &theme,
                            egui_phosphor::regular::X,
                            "Close update",
                            false,
                            28.0,
                            14.0,
                        )
                        .clicked()
                        {
                            self.update_open = false;
                        }
                    });
                });
                ui.label(
                    RichText::new(format!(
                        "Installed: {}  ·  Latest: {}",
                        env!("CARGO_PKG_VERSION"),
                        release.version
                    ))
                    .font(FontId::new(fonts::fs(12.0), fonts::ui()))
                    .color(p.text_secondary),
                );
                dialog_rule(ui, &theme, u);
                egui::ScrollArea::vertical()
                    .id_salt(("release-notes", &release.version))
                    .max_height((geo.scroll_h - theme.control_height() - 48.0 * u).max(48.0 * u))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for line in release
                            .notes
                            .lines()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .take(12)
                        {
                            if let Some(title) = line.strip_prefix("### ") {
                                dialog_subheading(ui, &theme, title);
                            } else {
                                let text = match line.strip_prefix("- ") {
                                    Some(item) => format!("• {item}"),
                                    None => line.to_owned(),
                                };
                                ui.label(
                                    RichText::new(text)
                                        .font(FontId::new(fonts::fs(13.0), fonts::ui()))
                                        .color(p.text_primary),
                                );
                            }
                        }
                    });
                ui.hyperlink_to(
                    RichText::new("Full release notes on GitHub").color(p.accent),
                    &url,
                );
                ui.add_space(8.0 * u);
                ui.horizontal(|ui| {
                    if widgets::button(ui, &theme, "Skip this version", None, ButtonKind::Ghost)
                        .clicked()
                    {
                        self.cfg.updates.skipped = Some(release.version.to_string());
                        self.cfg_dirty = true;
                        self.update_open = false;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if widgets::button(ui, &theme, "Download", None, ButtonKind::Primary)
                            .on_hover_text("Choose a download on GitHub")
                            .clicked()
                        {
                            ctx.open_url(egui::OpenUrl::new_tab(url));
                        }
                        if widgets::button(ui, &theme, "Later", None, ButtonKind::Secondary)
                            .on_hover_text("Hide this update until you restart LiltMD")
                            .clicked()
                        {
                            self.deferred_update = Some(release.version.clone());
                            self.update_open = false;
                        }
                    });
                });
            });
    }

    pub fn show_about_window(&mut self, ctx: &egui::Context) {
        if !self.about_open {
            return;
        }
        let theme = self.theme;
        let p = theme.palette;
        let u = theme.unit();
        let geo = responsive_window(ctx.content_rect().size(), u, 400.0, 640.0, 12.0 * u, 48.0);
        let frame = widgets::dialog_frame(&theme, geo.margin);
        let modal = egui::Modal::new(egui::Id::new("liltmd-about-modal"))
            .frame(frame)
            .backdrop_color(p.overlay)
            .show(ctx, |ui| {
                ui.set_width(geo.content_w);
                ui.spacing_mut().item_spacing.y = DIALOG_ITEM_GAP * u;
                ui.horizontal(|ui| {
                    widgets::brand_mark(ui, 44.0 * u);
                    ui.add_space(10.0 * u);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0 * u;
                        widgets::dialog_title(ui, &theme, "LiltMD");
                        ui.label(
                            RichText::new(format!(
                                "Version {} · native Markdown editor",
                                env!("CARGO_PKG_VERSION")
                            ))
                            .font(FontId::new(fonts::fs(12.0), fonts::ui()))
                            .color(p.text_secondary),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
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
                            ui.close();
                        }
                    });
                });
                dialog_rule(ui, &theme, u);
                egui::ScrollArea::vertical()
                    .id_salt("about-scroll")
                    .max_height(geo.scroll_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0 * u;
                        ui.label(
                            RichText::new("A calm, native place to write Markdown. Three synchronized views (source, visual and preview) over one authoritative, source-preserving document buffer.")
                                .font(FontId::new(fonts::fs(13.5), fonts::family(fonts::DOC_SERIF)))
                                .color(p.text_primary),
                        );
                        ui.hyperlink_to(RichText::new("View on GitHub").color(p.accent), updates::REPO);
                        dialog_rule(ui, &theme, u);
                        for (label, value) in [
                            ("Engine", "liltmd-core (ropey, comrak, pulldown-cmark, syntect)".to_string()),
                            ("Interface", "Rust · egui 0.38 · eframe · wgpu".to_string()),
                            ("Docking", "egui_dock".to_string()),
                            (
                                "Preview",
                                "Native renderer with math and Mermaid".to_string(),
                            ),
                            ("Fonts", "Geist · Source Sans 3 · Fira Sans · Spectral · IBM Plex Mono (SIL OFL 1.1)".to_string()),
                            ("Document engine", format!("liltmd-core {}", liltmd_core::version())),
                        ] {
                            about_info_row(ui, &theme, label, &value);
                        }
                        ui.add_space(10.0 * u);
                        ui.label(
                            RichText::new("Licensed under the MIT License. Third-party licenses are listed in docs/DEPENDENCIES.md.")
                                .font(FontId::new(fonts::fs(11.0), fonts::ui()))
                                .color(p.text_tertiary),
                        );
                        ui.add_space(10.0 * u);
                    });
            });
        if modal.should_close() {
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
    gap: f32,
}

fn responsive_window(
    viewport: Vec2,
    u: f32,
    base_w: f32,
    max_h_cap: f32,
    top_inset: f32,
    header_units: f32,
) -> WindowGeometry {
    let margin = DIALOG_MARGIN * u;
    let gap = DIALOG_EDGE_GAP * u;
    let max_outer_w = (viewport.x - gap * 2.0).max(240.0);
    let content_w = (base_w * u).min((max_outer_w - margin * 2.0).max(220.0));
    let outer_h = (viewport.y - top_inset - gap).max(180.0).min(max_h_cap * u);
    let header_h = header_units * u;
    let inner_h = (outer_h - margin * 2.0).max(80.0);
    let header_block = header_h + (DIALOG_ITEM_GAP + DIALOG_RULE_GAP * 2.0) * u + 1.0;
    let scroll_h = (inner_h - header_block - DIALOG_ITEM_GAP * u).max(60.0);
    WindowGeometry {
        content_w,
        outer_h,
        margin,
        scroll_h,
        gap,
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
    let width = ui.available_width().max(160.0 * u);
    let sw = 17.0 * u;
    let text_x_offset = (8.0 + 34.0 + 3.0 + 10.0) * u;
    let reserve_right = 24.0 * u;
    let text_width = (width - text_x_offset - reserve_right).max(60.0 * u);
    let label_galley = ui.painter().layout(
        label.to_string(),
        FontId::new(
            fonts::fs(12.5),
            if active {
                fonts::ui_semibold()
            } else {
                fonts::ui_medium()
            },
        ),
        Color32::PLACEHOLDER,
        text_width,
    );
    let height = (label_galley.size().y + 12.0 * u).max(34.0 * u);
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
    if response.gained_focus() {
        ui.scroll_to_rect(rect.expand(4.0 * u), None);
    }
    // Swatches: light card then dark card, each with an accent dot.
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
    let color = if active {
        p.accent_text
    } else if hovered {
        p.text_primary
    } else {
        p.text_secondary
    };
    ui.painter().galley(
        Pos2::new(
            rect.left() + text_x_offset,
            rect.center().y - label_galley.size().y / 2.0,
        ),
        label_galley,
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
    fn shortcuts_help_uses_macos_command_symbols() {
        let keys = |label: &str| {
            SHORTCUT_SECTIONS
                .iter()
                .flat_map(|(_, rows)| rows.iter())
                .find(|(row, _)| *row == label)
                .unwrap_or_else(|| panic!("missing shortcut row {label}"))
                .1
        };
        let ctx = egui::Context::default();
        ctx.set_os(egui::os::OperatingSystem::Windows);
        for (label, expected) in [
            ("New document", "⌘N"),
            ("Save as", "⇧⌘S"),
            ("Next / previous tab", "⌘Tab / ⇧⌘Tab"),
            ("Strikethrough", "⇧⌘X"),
            ("Headings 1–6 / paragraph", "⌘1…6 / ⌘0"),
            ("Source / visual / preview", "⌥1 / ⌥2 / ⌥3"),
            ("Toggle sidebar", "⌘\\"),
            ("Distraction-free", "F11 or ⇧⌘M"),
            ("Settings", "⌘,"),
            ("Quit", "⌘Q"),
        ] {
            assert_eq!(
                widgets::mac_shortcuts(keys(label), egui::ModifierNames::SYMBOLS),
                expected,
                "{label}"
            );
        }
        for (_, rows) in SHORTCUT_SECTIONS {
            for (_, raw) in *rows {
                assert_eq!(widgets::localize_shortcuts(&ctx, raw), *raw);
                let mac = widgets::mac_shortcuts(raw, egui::ModifierNames::SYMBOLS);
                assert!(!mac.contains("Ctrl+"), "{mac}");
                assert!(!mac.contains("Alt+"), "{mac}");
            }
        }
    }

    #[test]
    fn shortcuts_window_renders_macos_and_windows_labels() {
        use egui::os::OperatingSystem::{Mac, Nix, Windows};
        for (os, expected, unexpected) in [
            (Windows, "Ctrl+N", "Cmd+N"),
            (Nix, "Ctrl+N", "Cmd+N"),
            (Mac, "Cmd+N", "Ctrl+N"),
        ] {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(900., 800.));
            let ctx = egui::Context::default();
            let dir = tempfile::tempdir().unwrap();
            let mut app = crate::app::screenshot_app(&ctx, dir.path());
            ctx.set_os(os);
            app.shortcuts_open = true;
            let mut draw = || {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |_| {
                    app.show_shortcuts_window(&ctx);
                });
                output.textures_delta.clear();
                output
            };
            draw();
            let output = draw();
            let labels: Vec<_> = crate::app::painted_text(&output)
                .map(|text| text.galley.text().to_string())
                .collect();
            assert!(labels.iter().any(|label| label == expected), "{labels:?}");
            assert!(!labels.iter().any(|label| label.contains("On macOS")));
            assert!(
                !labels.iter().any(|label| label == unexpected),
                "{labels:?}"
            );
        }
    }

    #[test]
    fn dialogs_fit_small_windows_at_max_scale_and_density_with_shared_headings() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(680., 460.));
        for which in ["settings", "shortcuts", "about", "updates"] {
            let ctx = egui::Context::default();
            let dir = tempfile::tempdir().unwrap();
            let mut app = crate::app::screenshot_app(&ctx, dir.path());
            app.cfg.typography.ui_scale = 1.3;
            app.cfg.toolbar_density = 2;
            app.reload_theme(&ctx, crate::theme::ResolvedTheme::Light);
            app.settings_open = which == "settings";
            app.shortcuts_open = which == "shortcuts";
            app.about_open = which == "about";
            if which == "updates" {
                crate::commands::setup_demo(&mut app, "updates", &ctx);
            }
            let mut draw = || {
                let input = egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                };
                let mut output = ctx.run_ui(input, |_| {
                    app.show_settings_window(&ctx);
                    app.show_shortcuts_window(&ctx);
                    app.show_about_window(&ctx);
                    app.show_update_window(&ctx);
                });
                output.textures_delta.clear();
                output
            };
            draw(); // egui measures floating windows before painting them.
            let output = draw();
            let shape = |label: &str| {
                crate::app::painted_text(&output)
                    .find(|t| t.galley.text() == label)
                    .unwrap_or_else(|| panic!("missing {label}"))
            };
            let bounds = |label: &str| {
                let rect = shape(label).visual_bounding_rect();
                assert!(screen.contains_rect(rect), "{which} {label}: {rect:?}");
                rect
            };
            let title = match which {
                "settings" => "Settings",
                "shortcuts" => "Keyboard shortcuts",
                "updates" => "Update available",
                _ => "LiltMD",
            };
            let title_shape = shape(title);
            let title_rect = title_shape.visual_bounding_rect();
            assert!(
                screen.contains_rect(title_rect),
                "{which} {title}: {title_rect:?}"
            );
            let format = &title_shape.galley.job.sections[0].format;
            assert_eq!(format.font_id.family, fonts::ui_semibold(), "{which}");
            assert_eq!(format.font_id.size, 18.0 * 1.3, "{which}");
            match which {
                "settings" => {
                    assert!(bounds("Theme mode").top() > title_rect.bottom());
                    assert!(bounds("Interface scale").top() > bounds("Theme mode").bottom());
                }
                "shortcuts" => {
                    let shortcut = widgets::localize_shortcuts(&ctx, "Ctrl+N");
                    assert!(!bounds("New document").intersects(bounds(&shortcut)));
                }
                "updates" => {
                    assert!(!bounds("Skip this version").intersects(bounds("Download")));
                    assert!(!bounds("Later").intersects(bounds("Download")));
                }
                _ => {
                    assert!(bounds("Engine").top() > title_rect.bottom());
                    assert!(bounds("View on GitHub").top() > title_rect.bottom());
                }
            }
        }
    }

    #[test]
    fn responsive_dialog_margins_are_scaled_and_fit_min_viewport() {
        let viewport = Vec2::new(680., 460.);
        for u in [0.8 * 0.88, 1.0, 1.3 * 1.14] {
            let cases = [
                (404., 760., 42.0 * u + 8.0 * u, 28.),
                (560., 640., 12.0 * u, 28.),
                (400., 640., 12.0 * u, 48.),
            ];
            for (base_w, cap, top_inset, header_units) in cases {
                let geo = responsive_window(viewport, u, base_w, cap, top_inset, header_units);
                let base_margin = geo.margin / u;
                assert!(
                    (20.0..=24.0).contains(&base_margin),
                    "margin {base_margin}pt at u={u}"
                );
                assert!(geo.outer_h <= viewport.y, "height at u={u}");
                assert!(geo.scroll_h >= 60.0, "scroll height at u={u}");
                let outer_w = geo.content_w + geo.margin * 2.0;
                assert!(
                    outer_w <= viewport.x - geo.gap * 2.0 + 0.01,
                    "width {outer_w} at u={u}"
                );
                assert!(geo.content_w > 0.0);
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

    const LARGE: Vec2 = Vec2::new(1360., 860.);
    const SMALL: Vec2 = Vec2::new(680., 460.);
    const CATEGORIES: [&str; 6] = [
        "Appearance",
        "Typography",
        "Editor",
        "Workspace",
        "Accessibility",
        "Updates",
    ];

    fn draw(
        app: &mut LiltMdApp,
        ctx: &egui::Context,
        screen: Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, screen)),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |_| {
            app.show_settings_window(ctx);
            app.show_about_window(ctx);
        });
        output.textures_delta.clear();
        output
    }

    fn labels(output: &egui::FullOutput) -> Vec<String> {
        crate::app::painted_text(output)
            .map(|t| t.galley.text().to_string())
            .collect()
    }

    fn rect_of(output: &egui::FullOutput, label: &str) -> Rect {
        crate::app::painted_text(output)
            .find(|t| t.galley.text() == label)
            .unwrap_or_else(|| panic!("missing {label}: {:?}", labels(output)))
            .visual_bounding_rect()
    }

    fn click_label(app: &mut LiltMdApp, ctx: &egui::Context, screen: Vec2, label: &str) {
        draw(app, ctx, screen, vec![]);
        let output = draw(app, ctx, screen, vec![]);
        let pos = rect_of(&output, label).center();
        click_at(app, ctx, screen, pos);
    }

    fn click_at(app: &mut LiltMdApp, ctx: &egui::Context, screen: Vec2, pos: Pos2) {
        for pressed in [true, false] {
            let events = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ];
            draw(app, ctx, screen, events);
        }
        draw(app, ctx, screen, vec![]);
    }

    fn key_event(key: egui::Key) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]
    }

    fn scroll_to_bottom(app: &mut LiltMdApp, ctx: &egui::Context, screen: Vec2) {
        let pos = Pos2::new(screen.x * 0.55, screen.y * 0.5);
        draw(app, ctx, screen, vec![egui::Event::PointerMoved(pos)]);
        draw(
            app,
            ctx,
            screen,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, -100_000.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        draw(app, ctx, screen, vec![]);
    }

    #[test]
    fn interface_font_changes_labels_but_not_document_text() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.settings_open = true;
        let widths = || {
            [fonts::ui(), fonts::family(fonts::DOC_SANS)].map(|family| {
                ctx.fonts_mut(|fonts| {
                    fonts
                        .layout_no_wrap(
                            "Interface typography".into(),
                            FontId::new(16., family),
                            Color32::WHITE,
                        )
                        .size()
                        .x
                })
            })
        };
        draw(&mut app, &ctx, LARGE, vec![]);
        let [initial, document] = widths();
        assert_ne!(initial, document);
        click_label(&mut app, &ctx, LARGE, "Fira Sans");
        assert_eq!(widths(), [document, document]);
        click_label(&mut app, &ctx, LARGE, "Source Sans 3");
        let [source, unchanged] = widths();
        assert_ne!(source, initial);
        assert_ne!(source, document);
        assert_eq!(unchanged, document);
        click_label(&mut app, &ctx, LARGE, "Geist");
        assert_eq!(widths(), [initial, document]);
    }

    #[test]
    fn geist_document_survives_interface_change_and_reload() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.settings_open = true;
        draw(&mut app, &ctx, LARGE, vec![]);
        assert_eq!(
            app.cfg.typography.body_family(),
            fonts::family(fonts::DOC_SERIF)
        );
        click_label(&mut app, &ctx, LARGE, "Typography");
        click_label(&mut app, &ctx, LARGE, "Geist");
        click_label(&mut app, &ctx, LARGE, "Appearance");
        click_label(&mut app, &ctx, LARGE, "Fira Sans");
        app.cfg.save(&app.paths).unwrap();
        let saved = crate::config::Config::load(&app.paths);
        assert_eq!(saved.ui_font, fonts::UiFont::FiraSans);
        assert_eq!(saved.typography.doc_font.label(), "Geist");
        ctx.fonts(|f| {
            let families = &f.definitions().families;
            assert_eq!(families[&fonts::ui()][0], "fira-regular");
            assert_eq!(
                families[&saved.typography.body_family()][0],
                "geist-regular"
            );
            assert_eq!(
                families[&saved.typography.body_bold_family()][0],
                "geist-bold"
            );
            assert_eq!(
                families[&saved.typography.body_italic_family()][0],
                "geist-italic"
            );
        });
    }

    #[test]
    fn settings_uses_sidebar_on_large_and_top_selector_on_small() {
        let large_ctx = egui::Context::default();
        let large_dir = tempfile::tempdir().unwrap();
        let mut large = crate::app::screenshot_app(&large_ctx, large_dir.path());
        large.settings_open = true;
        draw(&mut large, &large_ctx, LARGE, vec![]);
        let large_out = draw(&mut large, &large_ctx, LARGE, vec![]);
        let large_labels = labels(&large_out);
        for category in CATEGORIES {
            assert!(
                large_labels.iter().any(|l| l == category),
                "{category}: {large_labels:?}"
            );
        }
        let typography = rect_of(&large_out, "Typography");
        let theme_mode = rect_of(&large_out, "Theme mode");
        assert!(
            typography.right() < theme_mode.left(),
            "sidebar {typography:?} should sit left of content {theme_mode:?}"
        );
        let version = rect_of(&large_out, concat!("LiltMD v", env!("CARGO_PKG_VERSION")));
        let about = rect_of(&large_out, "About LiltMD");
        assert!(
            version.top() > theme_mode.bottom(),
            "footer stays at the bottom"
        );
        assert!(about.top() > theme_mode.bottom());
        assert!(large_rect().contains_rect(version));
        assert!(large_rect().contains_rect(about));

        let small_ctx = egui::Context::default();
        let small_dir = tempfile::tempdir().unwrap();
        let mut small = crate::app::screenshot_app(&small_ctx, small_dir.path());
        small.cfg.typography.ui_scale = 1.3;
        small.cfg.toolbar_density = 2;
        small.reload_theme(&small_ctx, crate::theme::ResolvedTheme::Light);
        small.settings_open = true;
        draw(&mut small, &small_ctx, SMALL, vec![]);
        let small_out = draw(&mut small, &small_ctx, SMALL, vec![]);
        let small_labels = labels(&small_out);
        for category in CATEGORIES {
            assert!(
                small_labels.iter().any(|l| l == category),
                "{category}: {small_labels:?}"
            );
            let rect = rect_of(&small_out, category);
            assert!(small_rect().contains_rect(rect), "{category}: {rect:?}");
        }
        let title = rect_of(&small_out, "Settings");
        let top_selector = rect_of(&small_out, "Typography");
        let content = rect_of(&small_out, "Theme mode");
        assert!(
            top_selector.top() > title.bottom(),
            "selector sits under the header"
        );
        assert!(
            content.top() > top_selector.bottom(),
            "content sits under the selector"
        );
    }

    fn large_rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, LARGE)
    }

    fn small_rect() -> Rect {
        Rect::from_min_size(Pos2::ZERO, SMALL)
    }

    #[test]
    fn settings_groups_editor_visual_controls_and_accessibility() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.settings_open = true;
        click_label(&mut app, &ctx, LARGE, "Editor");
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        let text = labels(&out);
        assert!(text.iter().any(|l| l == "Source editor"), "{text:?}");
        assert!(text.iter().any(|l| l == "Visual editor"), "{text:?}");
        assert!(
            text.iter().any(|l| l == "Show Markdown markers"),
            "{text:?}"
        );
        assert!(!text.iter().any(|l| l == "Reduce motion"), "{text:?}");

        click_label(&mut app, &ctx, LARGE, "Accessibility");
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        let text = labels(&out);
        assert!(text.iter().any(|l| l == "Reduce motion"), "{text:?}");
        assert!(
            !text.iter().any(|l| l == "Show Markdown markers"),
            "{text:?}"
        );

        click_label(&mut app, &ctx, LARGE, "Typography");
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        let text = labels(&out);
        assert!(text.iter().any(|l| l == "Reset typography…"), "{text:?}");
        assert!(!text.iter().any(|l| l == "Reset workspace…"), "{text:?}");

        click_label(&mut app, &ctx, LARGE, "Workspace");
        scroll_to_bottom(&mut app, &ctx, LARGE);
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        let text = labels(&out);
        assert!(text.iter().any(|l| l == "Reset workspace…"), "{text:?}");
    }

    #[test]
    fn settings_shows_full_long_theme_names_and_plain_instructions() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        let name = "A Very Long Custom Theme Name For Testing";
        let spec = crate::themes::spec_from_palette(name, false, &app.theme.palette);
        app.custom_themes.push(spec);
        app.settings_open = true;
        draw(&mut app, &ctx, LARGE, vec![]);
        scroll_to_bottom(&mut app, &ctx, LARGE);
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        let text = labels(&out);
        assert!(text.iter().any(|l| l == name), "{text:?}");
        let joined = text.join("\n");
        assert!(!joined.contains("bg_app"), "{joined}");
        assert!(!joined.contains("hex colours"), "{joined}");
        assert!(joined.contains("themes folder"), "{joined}");
    }

    #[test]
    fn settings_resets_require_confirmation() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.cfg.typography.doc_font_size = 24.0;
        app.settings_open = true;
        click_label(&mut app, &ctx, LARGE, "Typography");
        scroll_to_bottom(&mut app, &ctx, LARGE);
        click_label(&mut app, &ctx, LARGE, "Reset typography…");
        assert_eq!(app.cfg.typography.doc_font_size, 24.0);
        scroll_to_bottom(&mut app, &ctx, LARGE);
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        assert!(
            labels(&out).iter().any(|l| l == "Cancel"),
            "{:?}",
            labels(&out)
        );
        click_label(&mut app, &ctx, LARGE, "Cancel");
        assert_eq!(app.cfg.typography.doc_font_size, 24.0);
        scroll_to_bottom(&mut app, &ctx, LARGE);
        click_label(&mut app, &ctx, LARGE, "Reset typography…");
        scroll_to_bottom(&mut app, &ctx, LARGE);
        click_label(&mut app, &ctx, LARGE, "Reset typography");
        assert_eq!(app.cfg.typography.doc_font_size, 16.0);

        app.sidebar_visible = false;
        app.toolbar_visible = false;
        click_label(&mut app, &ctx, LARGE, "Workspace");
        scroll_to_bottom(&mut app, &ctx, LARGE);
        click_label(&mut app, &ctx, LARGE, "Reset workspace…");
        assert!(!app.sidebar_visible && !app.toolbar_visible);
        scroll_to_bottom(&mut app, &ctx, LARGE);
        click_label(&mut app, &ctx, LARGE, "Cancel");
        assert!(!app.sidebar_visible && !app.toolbar_visible);
        scroll_to_bottom(&mut app, &ctx, LARGE);
        click_label(&mut app, &ctx, LARGE, "Reset workspace…");
        scroll_to_bottom(&mut app, &ctx, LARGE);
        click_label(&mut app, &ctx, LARGE, "Reset workspace");
        assert!(app.sidebar_visible && app.toolbar_visible);
    }

    #[test]
    fn settings_focuses_once_inside_modal_and_escape_closes() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.settings_open = true;
        draw(&mut app, &ctx, LARGE, vec![]);
        let first = ctx
            .memory(|m| m.focused())
            .expect("settings requests initial focus");
        let layer = ctx.read_response(first).expect("focused widget").layer_id;
        assert_eq!(Some(layer), ctx.memory(|m| m.top_modal_layer()));
        draw(&mut app, &ctx, LARGE, key_event(egui::Key::Tab));
        let next = ctx
            .memory(|m| m.focused())
            .expect("Tab stays inside settings");
        assert_ne!(next, first);
        let next_layer = ctx.read_response(next).expect("focused widget").layer_id;
        assert_eq!(Some(next_layer), ctx.memory(|m| m.top_modal_layer()));
        draw(&mut app, &ctx, LARGE, vec![]);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(next),
            "focus request happens once"
        );
        draw(&mut app, &ctx, LARGE, key_event(egui::Key::Escape));
        assert!(!app.settings_open);
    }

    #[test]
    fn settings_theme_rows_scroll_into_view_when_focused_by_tab() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        for i in 0..16 {
            let name = format!("Custom Theme {i:02}");
            let spec = crate::themes::spec_from_palette(&name, false, &app.theme.palette);
            app.custom_themes.push(spec);
        }
        let last = "Deep Custom Theme At Bottom";
        let spec = crate::themes::spec_from_palette(last, false, &app.theme.palette);
        app.custom_themes.push(spec);
        app.settings_open = true;
        draw(&mut app, &ctx, LARGE, vec![]);
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        assert!(
            !labels(&out).iter().any(|l| l == last),
            "the last theme starts offscreen"
        );
        let mut revealed = false;
        for _ in 0..120 {
            draw(&mut app, &ctx, LARGE, key_event(egui::Key::Tab));
            let out = draw(&mut app, &ctx, LARGE, vec![]);
            if labels(&out).iter().any(|l| l == last) {
                revealed = true;
                break;
            }
        }
        assert!(revealed, "tabbing to the last theme scrolls it into view");
    }

    #[test]
    fn settings_keep_update_feedback_when_about_is_dismissed() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.settings_open = true;
        click_label(&mut app, &ctx, LARGE, "Updates");
        app.update_feedback = Some("Could not check GitHub for updates. Try again later.".into());
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        let text = labels(&out);
        assert!(
            text.iter().any(|l| l.contains("Could not check GitHub")),
            "{text:?}"
        );
        assert!(text.iter().any(|l| l == "Try again"), "{text:?}");
        assert!(
            text.iter()
                .any(|l| l == concat!("LiltMD v", env!("CARGO_PKG_VERSION"))),
            "{text:?}"
        );
        assert!(text.iter().any(|l| l == "About LiltMD"), "{text:?}");
        for target in [None, Some("Appearance"), Some(egui_phosphor::regular::X)] {
            click_label(&mut app, &ctx, LARGE, "About LiltMD");
            assert!(app.settings_open && app.about_open);
            let out = draw(&mut app, &ctx, LARGE, vec![]);
            assert!(labels(&out).iter().any(|l| l == "View on GitHub"));
            if let Some(label) = target {
                // Both dialogs have a close icon. Click the topmost matching label.
                let pos = crate::app::painted_text(&out)
                    .filter(|t| t.galley.text() == label)
                    .last()
                    .unwrap()
                    .visual_bounding_rect()
                    .center();
                click_at(&mut app, &ctx, LARGE, pos);
            } else {
                draw(&mut app, &ctx, LARGE, key_event(egui::Key::Escape));
            }
            assert!(app.settings_open && !app.about_open);
            let out = draw(&mut app, &ctx, LARGE, vec![]);
            assert!(labels(&out).iter().any(|l| l == "Try again"));
        }

        app.update_open = true;
        draw(&mut app, &ctx, LARGE, vec![]);
        assert!(!app.settings_open, "opening update details leaves Settings");
    }

    #[test]
    fn settings_reopen_after_external_close_starts_from_default_category() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.settings_open = true;
        draw(&mut app, &ctx, LARGE, vec![]);
        click_label(&mut app, &ctx, LARGE, "Editor");
        assert!(labels(&draw(&mut app, &ctx, LARGE, vec![]))
            .iter()
            .any(|l| l == "Source editor"));
        app.settings_open = false;
        draw(&mut app, &ctx, LARGE, vec![]);
        draw(&mut app, &ctx, LARGE, vec![]);
        app.settings_open = true;
        draw(&mut app, &ctx, LARGE, vec![]);
        let out = draw(&mut app, &ctx, LARGE, vec![]);
        let text = labels(&out);
        assert!(text.iter().any(|l| l == "Theme mode"), "{text:?}");
        assert!(!text.iter().any(|l| l == "Source editor"), "{text:?}");
    }
}
