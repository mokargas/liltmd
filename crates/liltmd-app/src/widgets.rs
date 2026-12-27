//! Bespoke widget primitives shared by every part of the interface. All
//! controls are painted from the design tokens in [`crate::theme`] so the app
//! never falls back to stock egui visuals. Sizes are scaled by the interface
//! scale (`font::fs` for text and icons, `theme.unit()` for boxes and
//! padding) so Settings → Appearance → Interface scale enlarges the whole
//! chrome consistently.

use eframe::egui::{
    self, Align2, Color32, CursorIcon, FontId, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};

use crate::fonts;
use crate::theme::{Palette, Theme};

pub fn phosphor(size: f32) -> FontId {
    FontId::new(fonts::fs(size), egui::FontFamily::Name("phosphor".into()))
}

/// A square icon-only button (32×32 at 100% scale).
pub fn icon_button(
    ui: &mut Ui,
    theme: &Theme,
    icon: &str,
    tooltip: &str,
    active: bool,
) -> Response {
    icon_button_sized(ui, theme, icon, tooltip, active, 32.0, 19.0)
}

/// Generic icon button. `size` and `icon_size` are base (100%) values and are
/// scaled by the theme's interface unit.
pub fn icon_button_sized(
    ui: &mut Ui,
    theme: &Theme,
    icon: &str,
    tooltip: &str,
    active: bool,
    size: f32,
    icon_size: f32,
) -> Response {
    let u = theme.unit();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size * u), Sense::click());
    let fg = tool_surface(ui, theme, rect, &response, active);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        phosphor(icon_size),
        fg,
    );
    tool_response(response, tooltip)
}

fn tool_response(response: Response, tooltip: &str) -> Response {
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), tooltip)
    });
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// Icon-only button with a destructive (danger) tone. Used for delete
/// actions such as removing table rows or columns, where the icon colour and
/// hover fill communicate that the action removes content.
pub fn icon_button_danger(
    ui: &mut Ui,
    theme: &Theme,
    icon: &str,
    tooltip: &str,
    size: f32,
    icon_size: f32,
) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size * u), Sense::click());
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let bg = if pressed {
        p.danger
    } else if hovered {
        p.danger_soft
    } else {
        Color32::TRANSPARENT
    };
    let fg = if !enabled {
        p.text_disabled
    } else if pressed {
        p.text_on_danger
    } else {
        p.danger
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, theme.radius(theme.metrics.radius_sm + 1), bg);
    }
    focus_ring(ui, theme, rect, response.has_focus());
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        phosphor(icon_size),
        fg,
    );
    tool_response(response, tooltip)
}

/// Icon + optional label button used in the main toolbar.
pub fn toolbar_button(
    ui: &mut Ui,
    theme: &Theme,
    icon: &str,
    label: Option<&str>,
    tooltip: &str,
    active: bool,
) -> Response {
    let u = theme.unit();
    let galley = label.map(|l| control_label(ui, l, 12.5, false));
    let text_w = galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
    let height = theme.control_height();
    let width = if label.is_some() {
        (11.0 + 18.0 + 6.0 + 11.0) * u + text_w
    } else {
        34.0 * u
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let fg = tool_surface(ui, theme, rect, &response, active);
    let painter = ui.painter();
    if let Some(galley) = galley {
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 11.0 * u + 9.0 * u, rect.center().y),
            Vec2::splat(18.0 * u),
        );
        painter.text(
            icon_rect.center(),
            Align2::CENTER_CENTER,
            icon,
            phosphor(17.0),
            fg,
        );
        let pos = Pos2::new(
            rect.left() + (11.0 + 18.0 + 6.0) * u,
            rect.center().y - galley.size().y / 2.0,
        );
        painter.galley(pos, galley, fg);
    } else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            phosphor(19.0),
            fg,
        );
    }
    tool_response(response, tooltip)
}

// Measure before allocation, but leave the colour for the interaction state at paint time.
fn control_label(ui: &Ui, label: &str, size: f32, selected: bool) -> std::sync::Arc<egui::Galley> {
    let family = if selected {
        fonts::ui_semibold()
    } else {
        fonts::ui_medium()
    };
    ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::new(fonts::fs(size), family),
        Color32::PLACEHOLDER,
    )
}

fn tool_surface(
    ui: &Ui,
    theme: &Theme,
    rect: Rect,
    response: &Response,
    selected: bool,
) -> Color32 {
    let p = &theme.palette;
    let (fill, ink) = match (
        response.enabled(),
        selected,
        response.is_pointer_button_down_on(),
        response.hovered(),
    ) {
        (false, _, _, _) => (Color32::TRANSPARENT, p.text_disabled),
        (_, true, true, _) => (p.accent_pressed, p.text_on_accent),
        (_, true, _, true) => (p.accent_hover, p.text_on_accent),
        (_, true, _, _) => (p.accent_soft, p.accent_text),
        (_, _, true, _) => (p.bg_active, p.text_primary),
        (_, _, _, true) => (p.bg_hover, p.text_primary),
        _ => (Color32::TRANSPARENT, p.text_secondary),
    };
    if fill != Color32::TRANSPARENT {
        ui.painter()
            .rect_filled(rect, theme.metrics.radius_md, fill);
    }
    focus_ring(ui, theme, rect, response.has_focus());
    ink
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

/// Text button with optional leading icon.
pub fn button(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    icon: Option<&str>,
    kind: ButtonKind,
) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let enabled = ui.is_enabled();
    let galley = control_label(ui, label, 13.0, false);
    let pad = 16.0 * u;
    let icon_w = if icon.is_some() {
        (16.0 + 6.0) * u
    } else {
        0.0
    };
    let width = pad * 2.0 + icon_w + galley.size().x;
    let height = theme.control_height();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let radius = theme.radius(theme.metrics.radius_md);
    let (bg, fg, border) = match kind {
        ButtonKind::Primary if !enabled => (p.bg_subtle, p.text_disabled, p.border_subtle),
        ButtonKind::Primary => {
            let bg = if pressed {
                p.accent_pressed
            } else if hovered {
                p.accent_hover
            } else {
                p.accent_fill
            };
            (bg, p.text_on_accent, Color32::TRANSPARENT)
        }
        ButtonKind::Secondary => {
            let bg = if !enabled {
                p.bg_subtle
            } else if pressed {
                p.bg_active
            } else if hovered {
                p.bg_hover
            } else {
                p.bg_elevated
            };
            let fg = if !enabled {
                p.text_disabled
            } else {
                p.text_primary
            };
            (
                bg,
                fg,
                if enabled {
                    p.border_strong
                } else {
                    p.border_subtle
                },
            )
        }
        ButtonKind::Ghost => (
            Color32::TRANSPARENT,
            tool_surface(ui, theme, rect, &response, false),
            Color32::TRANSPARENT,
        ),
        ButtonKind::Danger => {
            let bg = if !enabled {
                p.bg_subtle
            } else if pressed || hovered {
                p.danger
            } else {
                p.danger_soft
            };
            let fg = if !enabled {
                p.text_disabled
            } else if hovered || pressed {
                p.text_on_danger
            } else {
                p.danger
            };
            (bg, fg, Color32::TRANSPARENT)
        }
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, bg);
    }
    if border != Color32::TRANSPARENT {
        painter.rect_stroke(
            rect.shrink(0.5),
            radius,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    }
    if kind != ButtonKind::Ghost {
        focus_ring(ui, theme, rect, response.has_focus());
    }
    let mut x = rect.left() + pad;
    if let Some(icon) = icon {
        painter.text(
            Pos2::new(x + 8.0 * u, rect.center().y),
            Align2::CENTER_CENTER,
            icon,
            phosphor(16.0),
            fg,
        );
        x += (16.0 + 6.0) * u;
    }
    painter.galley(
        Pos2::new(x, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Small keyboard shortcut hint.
pub fn kbd(ui: &mut Ui, theme: &Theme, keys: &str) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let font = FontId::new(fonts::fs(10.5), fonts::ui_medium());
    let galley = ui
        .painter()
        .layout_no_wrap(keys.to_string(), font, p.text_secondary);
    let size = Vec2::new(galley.size().x + 12.0 * u, galley.size().y + 6.0 * u);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, theme.radius(4), p.bg_subtle);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        theme.radius(4),
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );
    ui.painter().galley(
        Pos2::new(
            rect.left() + 6.0 * u,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        p.text_secondary,
    );
    response
}

/// Vertical hairline separator for toolbars.
pub fn v_separator(ui: &mut Ui, theme: &Theme) {
    let u = theme.unit();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(15.0 * u, 26.0 * u), Sense::hover());
    let x = rect.center().x;
    ui.painter().line_segment(
        [
            Pos2::new(x, rect.top() + 4.0 * u),
            Pos2::new(x, rect.bottom() - 4.0 * u),
        ],
        Stroke::new(1.0, theme.palette.border_strong),
    );
}

/// Horizontal hairline separator.
pub fn h_separator(ui: &mut Ui, theme: &Theme) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0, theme.palette.border_subtle),
    );
}

/// Small uppercase section label.
pub fn section_label(ui: &mut Ui, theme: &Theme, text: &str) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let galley = ui.painter().layout_no_wrap(
        text.to_uppercase(),
        FontId::new(fonts::fs(10.5), fonts::ui_semibold()),
        p.text_tertiary,
    );
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 20.0 * u), Sense::hover());
    ui.painter().galley(
        Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.0),
        galley,
        p.text_tertiary,
    );
    response
}

/// A selectable pill/chip.
pub fn chip(ui: &mut Ui, theme: &Theme, label: &str, active: bool, icon: Option<&str>) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let enabled = ui.is_enabled();
    let galley = control_label(ui, label, 12.0, active);
    let icon_w = if icon.is_some() { 18.0 * u } else { 0.0 };
    let size = Vec2::new(galley.size().x + icon_w + 20.0 * u, 26.0 * u);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hovered = enabled && response.hovered();
    let bg = if active {
        p.accent_soft
    } else if hovered {
        p.bg_hover
    } else {
        p.bg_elevated
    };
    let fg = if !enabled {
        p.text_disabled
    } else if active {
        p.accent_text
    } else if hovered {
        p.text_primary
    } else {
        p.text_secondary
    };
    let radius = theme.radius((rect.height() / 2.0).round() as u8);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::CheckBox, enabled, active, label)
    });
    ui.painter().rect_filled(rect, radius, bg);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        radius,
        Stroke::new(
            1.0,
            if active {
                p.accent_text
            } else {
                p.border_strong
            },
        ),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 9.0 * u;
    if let Some(icon) = icon {
        ui.painter().text(
            Pos2::new(x + 7.0 * u, rect.center().y),
            Align2::CENTER_CENTER,
            icon,
            phosphor(13.0),
            fg,
        );
        x += 18.0 * u;
    }
    focus_ring(ui, theme, rect, response.has_focus());
    ui.painter().galley(
        Pos2::new(x, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Width a segmented control with these options will occupy.
pub fn segmented_width(ui: &Ui, theme: &Theme, options: &[&str]) -> f32 {
    options
        .iter()
        .map(|opt| segment_width(ui, theme, opt))
        .sum::<f32>()
        + 4.0 * theme.unit()
}

fn segment_width(ui: &Ui, theme: &Theme, label: &str) -> f32 {
    control_label(ui, label, 12.0, true).size().x + 22.0 * theme.unit()
}

/// Segmented control. Returns `Some(index)` when the selection changed.
pub fn segmented(ui: &mut Ui, theme: &Theme, options: &[&str], selected: usize) -> Option<usize> {
    let p = &theme.palette;
    let u = theme.unit();
    let widths: Vec<_> = options
        .iter()
        .map(|opt| segment_width(ui, theme, opt))
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0 * u;
    let height = theme.control_height();
    let (rect, track) = ui.allocate_exact_size(Vec2::new(total, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, theme.radius(theme.metrics.radius_md + 1), p.bg_app);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        theme.radius(theme.metrics.radius_md + 1),
        Stroke::new(1.0, p.border_subtle),
        StrokeKind::Inside,
    );
    let mut changed = None;
    let mut x = rect.left() + 2.0 * u;
    for (i, opt) in options.iter().enumerate() {
        let w = widths[i];
        let seg = Rect::from_min_size(
            Pos2::new(x, rect.top() + 2.0 * u),
            Vec2::new(w, rect.height() - 4.0 * u),
        );
        let resp = ui
            .interact(seg, track.id.with(i), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let active = i == selected;
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::RadioButton, resp.enabled(), active, *opt)
        });
        if active {
            ui.painter()
                .rect_filled(seg, theme.radius(theme.metrics.radius_md), p.accent_soft);
            ui.painter().rect_stroke(
                seg.shrink(0.5),
                theme.radius(theme.metrics.radius_md),
                Stroke::new(1.0, p.accent_text),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(seg, theme.radius(theme.metrics.radius_md), p.bg_hover);
        }
        focus_ring(ui, theme, seg, resp.has_focus());
        let color = if !resp.enabled() {
            p.text_disabled
        } else if active {
            p.accent_text
        } else if resp.hovered() {
            p.text_primary
        } else {
            p.text_secondary
        };
        let galley = control_label(ui, opt, 12.0, active);
        ui.painter().galley(
            Pos2::new(
                seg.center().x - galley.size().x / 2.0,
                seg.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
        if resp.clicked() && !active {
            changed = Some(i);
        }
        x += w;
    }
    changed
}

/// Draw a soft card frame and run `add` inside it.
pub fn card<R>(ui: &mut Ui, theme: &Theme, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = &theme.palette;
    egui::Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(theme.radius(theme.metrics.radius_md))
        .inner_margin(egui::Margin::same(12))
        .show(ui, add)
        .inner
}

/// Shared floating dialog frame: elevated surface, subtle border, large
/// radius and shadow. `margin` is in logical points and is scaled by callers.
pub fn dialog_frame(theme: &Theme, margin: f32) -> egui::Frame {
    let p = &theme.palette;
    let margin = margin.round().clamp(0.0, i8::MAX as f32) as i8;
    egui::Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(theme.radius(theme.metrics.radius_lg))
        .inner_margin(egui::Margin::same(margin))
        .shadow(egui::Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: p.shadow,
        })
}

/// Shared dialog heading: 18pt semibold, scaled by the interface scale.
pub fn dialog_title(ui: &mut Ui, theme: &Theme, title: &str) -> Response {
    ui.label(
        egui::RichText::new(title)
            .font(FontId::new(fonts::fs(18.0), fonts::ui_semibold()))
            .color(theme.palette.text_primary),
    )
}

/// Simple hover tooltip helper for arbitrary responses.
pub fn tooltip(response: Response, text: &str) -> Response {
    if text.is_empty() {
        response
    } else {
        response.on_hover_text(text)
    }
}

/// Paint a subtle focus ring around `rect` when `focused`.
pub fn focus_ring(ui: &Ui, theme: &Theme, rect: Rect, focused: bool) {
    if focused {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            theme.radius(theme.metrics.radius_md + 1),
            Stroke::new(1.5, theme.palette.accent_text),
            StrokeKind::Outside,
        );
    }
}

/// Compute a centred document column inside `available`, capped at `max_width`.
pub fn document_column(available: Rect, max_width: f32, horizontal_padding: f32) -> Rect {
    let usable = (available.width() - horizontal_padding * 2.0).max(120.0);
    let width = usable.min(max_width);
    let left = available.left() + horizontal_padding + (usable - width) / 2.0;
    Rect::from_min_size(
        Pos2::new(left, available.top()),
        Vec2::new(width, available.height()),
    )
}

/// Truncate text for display in a single line.
pub fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Colour for a palette token with alpha applied (premultiplied safe helper).
pub fn with_alpha(c: Color32, alpha: u8) -> Color32 {
    let a = alpha as u32;
    Color32::from_rgba_premultiplied(
        (c.r() as u32 * a / 255) as u8,
        (c.g() as u32 * a / 255) as u8,
        (c.b() as u32 * a / 255) as u8,
        alpha,
    )
}

/// Convenience: palette access.
pub fn pal(theme: &Theme) -> &Palette {
    &theme.palette
}

/// A custom-painted menu row with optional icon, label and shortcut hint.
pub fn menu_item(
    ui: &mut Ui,
    theme: &Theme,
    icon: Option<&str>,
    label: &str,
    shortcut: Option<&str>,
    enabled: bool,
) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let width = ui.available_width().max(180.0 * u);
    let enabled = enabled && ui.is_enabled();
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, theme.control_height()), sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    focus_ring(ui, theme, rect, enabled && response.has_focus());
    let hovered = enabled && response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, theme.radius(theme.metrics.radius_sm + 1), p.bg_hover);
    }
    let fg = if !enabled {
        p.text_disabled
    } else {
        p.text_primary
    };
    let mut x = rect.left() + 10.0 * u;
    if let Some(icon) = icon {
        ui.painter().text(
            Pos2::new(x + 8.0 * u, rect.center().y),
            Align2::CENTER_CENTER,
            icon,
            phosphor(16.0),
            if enabled {
                p.accent_text
            } else {
                p.text_disabled
            },
        );
        x += 24.0 * u;
    }
    ui.painter().text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(fonts::fs(13.0), fonts::ui()),
        fg,
    );
    if let Some(shortcut) = shortcut {
        ui.painter().text(
            Pos2::new(rect.right() - 10.0 * u, rect.center().y),
            Align2::RIGHT_CENTER,
            shortcut,
            FontId::new(fonts::fs(11.0), fonts::ui()),
            if hovered {
                p.text_primary
            } else {
                p.text_tertiary
            },
        );
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A thin vertical scrollbar-less separator used inside popup menus.
pub fn menu_separator(ui: &mut Ui, theme: &Theme) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0, theme.palette.border_subtle),
    );
    ui.add_space(4.0);
}

/// Styled single-line input frame. Returns the inner response of the TextEdit.
pub fn input_field(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    text: &mut String,
    hint: &str,
    width: f32,
    request_focus: bool,
) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let pad_x = 10.0 * u;
    let pad_y = 6.0 * u;
    let output = egui::Frame::new()
        .fill(p.bg_editor)
        .stroke(Stroke::new(1.0, p.input_border))
        .corner_radius(theme.radius(theme.metrics.radius_md))
        .inner_margin(egui::Margin::symmetric(pad_x as i8, pad_y as i8))
        .show(ui, |ui| {
            let edit = egui::TextEdit::singleline(text)
                .id(id)
                .frame(egui::Frame::NONE)
                .hint_text(
                    egui::RichText::new(hint)
                        .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                        .color(p.text_tertiary),
                )
                .font(FontId::new(fonts::fs(12.5), fonts::ui()))
                .text_color(p.text_primary)
                .desired_width((width - pad_x * 2.0 - 2.0).max(60.0));
            edit.show(ui)
        });
    let response = output.inner.response.response;
    if request_focus {
        response.request_focus();
    }
    focus_ring(ui, theme, output.response.rect, response.has_focus());
    response
}

/// Width a toggle switch occupies.
pub fn switch_width(theme: &Theme) -> f32 {
    40.0 * theme.unit()
}

/// A compact toggle switch labelled with its row label for accessibility.
/// Returns the response; click toggles `on`.
pub fn switch(ui: &mut Ui, theme: &Theme, on: bool, label: &str) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let enabled = ui.is_enabled();
    let w = switch_width(theme);
    let h = 22.0 * u;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::CheckBox, enabled, on, label));
    let t = if ui.style().animation_time <= 0.0 {
        if on {
            1.0
        } else {
            0.0
        }
    } else {
        ui.ctx().animate_bool_with_time(response.id, on, 0.12)
    };
    let track = if !enabled {
        p.bg_subtle
    } else if on {
        p.accent
    } else {
        p.border_strong
    };
    let radius = (h / 2.0) as u8;
    ui.painter().rect_filled(rect, radius, track);
    let inset = h / 2.0;
    let knob_x = egui::lerp((rect.left() + inset)..=(rect.right() - inset), t);
    let knob = if !enabled {
        p.text_disabled
    } else if on {
        p.text_on_accent
    } else if p.is_dark {
        p.text_primary
    } else {
        p.bg_elevated
    };
    ui.painter()
        .circle_filled(Pos2::new(knob_x, rect.center().y), h / 2.0 - 3.0 * u, knob);
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            radius + 2,
            Stroke::new(1.5, p.accent_text),
            StrokeKind::Outside,
        );
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Width a stepper occupies.
pub fn stepper_width(theme: &Theme) -> f32 {
    (28.0 + 2.0 + 66.0 + 2.0 + 28.0) * theme.unit()
}

/// A numeric stepper laid out for a right-to-left settings row: `− value +`.
/// Returns true when the value changed.
pub fn stepper(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut f32,
    min: f32,
    max: f32,
    step: f32,
    suffix: &str,
) -> bool {
    let p = &theme.palette;
    let u = theme.unit();
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0 * u;
        if icon_button_sized(
            ui,
            theme,
            egui_phosphor::regular::PLUS,
            "Increase",
            false,
            28.0,
            14.0,
        )
        .clicked()
        {
            *value = (*value + step).clamp(min, max);
            changed = true;
        }
        let text = if suffix.is_empty() {
            format!("{value:.0}")
        } else {
            format!("{value:.0}{suffix}")
        };
        let (rect, _) = ui.allocate_exact_size(Vec2::new(66.0 * u, 28.0 * u), Sense::hover());
        ui.painter().rect_filled(rect, theme.radius(5), p.bg_subtle);
        ui.painter().rect_stroke(
            rect.shrink(0.5),
            theme.radius(5),
            Stroke::new(1.0, p.border_subtle),
            StrokeKind::Inside,
        );
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::new(fonts::fs(12.0), fonts::mono()),
            p.text_primary,
        );
        if icon_button_sized(
            ui,
            theme,
            egui_phosphor::regular::MINUS,
            "Decrease",
            false,
            28.0,
            14.0,
        )
        .clicked()
        {
            *value = (*value - step).clamp(min, max);
            changed = true;
        }
    });
    changed
}

/// Whether a settings row is too narrow to keep the label and control on one line.
pub fn setting_row_stacked(width: f32, label_w: f32, control_w: f32, u: f32) -> bool {
    label_w + control_w + 12.0 * u > width
}

/// A settings row: label on the left, control on the right. When the row is
/// too narrow for both, the control moves below the label.
pub fn setting_row(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    hint: &str,
    control_w: f32,
    add: impl FnOnce(&mut Ui),
) {
    let p = &theme.palette;
    let u = theme.unit();
    let width = ui.available_width();
    let label_font = FontId::new(fonts::fs(12.5), fonts::ui_medium());
    let label_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), label_font, p.text_primary);
    let label_h = label_galley.size().y;
    let stacked = setting_row_stacked(width, label_galley.size().x, control_w, u);
    let control_h = theme.control_height();
    if stacked {
        let (rect, _) = ui.allocate_exact_size(
            Vec2::new(width, label_h + 6.0 * u + control_h + 2.0 * u),
            Sense::hover(),
        );
        ui.painter().galley(
            Pos2::new(rect.left(), rect.top()),
            label_galley,
            p.text_primary,
        );
        let control_rect = Rect::from_min_size(
            Pos2::new(rect.left(), rect.top() + label_h + 6.0 * u),
            Vec2::new(width, control_h),
        );
        if !hint.is_empty() {
            let resp = ui.interact(rect, ui.id().with(("row-hint", label)), Sense::hover());
            resp.on_hover_text(hint);
        }
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(control_rect)
                .id_salt(("liltmd-setting-row", label))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        add(&mut child);
    } else {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 38.0 * u), Sense::hover());
        ui.painter().galley(
            Pos2::new(rect.left(), rect.center().y - label_h / 2.0),
            label_galley,
            p.text_primary,
        );
        if !hint.is_empty() {
            let resp = ui.interact(rect, ui.id().with(("row-hint", label)), Sense::hover());
            resp.on_hover_text(hint);
        }
        // Unique id scope per row so repeated controls (a segmented "Compact" in
        // two different rows, steppers, switches) never share widget ids.
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .id_salt(("liltmd-setting-row", label))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        add(&mut child);
    }
}

/// The window mark stays the same across themes. egui caches the embedded PNG.
pub fn brand_mark(ui: &mut Ui, size: f32) -> Response {
    ui.add(
        egui::Image::new(egui::include_image!("../../../assets/icons/liltmd-256.png"))
            .fit_to_exact_size(Vec2::splat(size)),
    )
}

pub fn wordmark(ui: &mut Ui, theme: &Theme, size: f32) -> Response {
    ui.label(
        egui::RichText::new("LiltMD")
            .font(FontId::new(
                fonts::fs(size),
                fonts::family(fonts::DOC_SERIF_SEMIBOLD),
            ))
            .color(theme.palette.text_primary),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_labels_use_the_same_foreground_as_their_icons() {
        use crate::theme::ResolvedTheme;
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        for mode in [ResolvedTheme::Light, ResolvedTheme::Dark] {
            let theme = Theme::new(mode);
            let icon = egui_phosphor::regular::FILE_PLUS;
            for toolbar in [false, true] {
                let mut output = ctx.run_ui(Default::default(), |ui| {
                    if toolbar {
                        toolbar_button(ui, &theme, icon, Some("Layout"), "", true);
                    } else {
                        button(ui, &theme, "New document", Some(icon), ButtonKind::Primary);
                    }
                });
                output.textures_delta.clear();
                let expected = if toolbar {
                    theme.palette.accent_text
                } else {
                    theme.palette.text_on_accent
                };
                // Check final glyph colors, not the fallback supplied to Painter::galley.
                output
                    .shapes
                    .retain(|s| matches!(s.shape, egui::Shape::Text(_)));
                let label = if toolbar { "Layout" } else { "New document" };
                for text in [icon, label] {
                    assert!(
                        crate::app::painted_text(&output).any(|t| t.galley.text().contains(text))
                    );
                }
                let mut painted = false;
                for draw in ctx.tessellate(output.shapes, output.pixels_per_point) {
                    if let egui::epaint::Primitive::Mesh(mesh) = draw.primitive {
                        for vertex in &mesh.vertices {
                            painted = true;
                            assert_eq!(vertex.color, expected, "{mode:?}, toolbar={toolbar}");
                        }
                    }
                }
                assert!(painted, "missing button glyphs");
            }
        }
    }

    #[test]
    fn setting_row_moves_the_switch_below_the_label_when_space_is_tight() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let mut theme = Theme::with_scale(crate::theme::ResolvedTheme::Light, 1.3);
        theme.chrome_scale = Theme::density_factor(2);
        let label = "Wrap long lines in Source";
        for (width, stacked) in [(400., false), (170., true)] {
            let mut control = Rect::NOTHING;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                setting_row(ui, &theme, label, "", switch_width(&theme), |ui| {
                    control = switch(ui, &theme, true, label).rect;
                });
            });
            output.textures_delta.clear();
            let text = crate::app::painted_text(&output)
                .find(|t| t.galley.text() == label)
                .unwrap()
                .visual_bounding_rect();
            assert!(control.is_positive() && control.right() <= width);
            assert!(!control.intersects(text));
            assert_eq!(control.top() >= text.bottom(), stacked);
        }
    }

    #[test]
    fn dialog_frame_and_title_share_theme_tokens_and_heading_style() {
        use crate::theme::ResolvedTheme;
        for mode in [ResolvedTheme::Light, ResolvedTheme::Dark] {
            let theme = Theme::new(mode);
            let frame = dialog_frame(&theme, 22.0);
            assert_eq!(frame.fill, theme.palette.bg_elevated);
            assert_eq!(frame.stroke.color, theme.palette.border_subtle);
            assert_eq!(frame.stroke.width, 1.0);
            assert_eq!(frame.corner_radius, theme.radius(theme.metrics.radius_lg));
            assert_eq!(frame.inner_margin, egui::Margin::same(22));
            assert_eq!(frame.shadow.color, theme.palette.shadow);

            let ctx = egui::Context::default();
            fonts::install(&ctx);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                dialog_title(ui, &theme, "Rename preset");
            });
            output.textures_delta.clear();
            let text = crate::app::painted_text(&output)
                .find(|t| t.galley.text() == "Rename preset")
                .expect("dialog title");
            let format = &text.galley.job.sections[0].format;
            assert_eq!(format.font_id.family, fonts::ui_semibold());
            assert_eq!(format.font_id.size, fonts::fs(18.0));
            assert_eq!(format.color, theme.palette.text_primary);
        }
    }

    #[test]
    fn switch_reports_checkbox_metadata_with_exact_label_and_state() {
        use crate::theme::ResolvedTheme;
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        ctx.enable_accesskit();
        let theme = Theme::new(ResolvedTheme::Dark);
        for on in [true, false] {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                switch(ui, &theme, on, "Word wrap");
            });
            output.textures_delta.clear();
            let update = output
                .platform_output
                .accesskit_update
                .as_ref()
                .expect("accesskit update");
            let node = update
                .nodes
                .iter()
                .map(|(_, node)| node)
                .find(|node| {
                    node.role() == egui::accesskit::Role::CheckBox
                        && node.label() == Some("Word wrap")
                })
                .expect("checkbox node");
            let expected = if on {
                egui::accesskit::Toggled::True
            } else {
                egui::accesskit::Toggled::False
            };
            assert_eq!(node.toggled(), Some(expected));
        }
    }

    #[test]
    fn dark_input_field_border_uses_high_contrast_palette_token() {
        use crate::theme::ResolvedTheme;
        let theme = Theme::new(ResolvedTheme::Dark);
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let mut text = String::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            input_field(
                ui,
                &theme,
                Id::new("test-input"),
                &mut text,
                "Hint",
                180.0,
                false,
            );
        });
        output.textures_delta.clear();
        let stroked = output.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Rect(rect) => rect.stroke.color == theme.palette.input_border,
            _ => false,
        });
        assert!(
            stroked,
            "input_field should paint its border with input_border"
        );
    }
}
