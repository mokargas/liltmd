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
use std::borrow::Cow;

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
    reveal_focus(ui, &response);
    tool_response(response, tooltip)
}

fn tool_response(response: Response, tooltip: &str) -> Response {
    let tooltip = localize_shortcuts(&response.ctx, tooltip);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            response.enabled(),
            tooltip.as_ref(),
        )
    });
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip.into_owned())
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
    reveal_focus(ui, &response);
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
    reveal_focus(ui, &response);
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
    reveal_focus(ui, &response);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

pub fn localize_shortcuts<'a>(ctx: &egui::Context, text: &'a str) -> Cow<'a, str> {
    if !text.contains('+') || !ctx.os().is_mac() {
        return Cow::Borrowed(text);
    }
    let symbols = mac_shortcut_symbols(ctx);
    Cow::Owned(mac_shortcuts(
        text,
        if symbols {
            egui::ModifierNames::SYMBOLS
        } else {
            egui::ModifierNames::NAMES
        },
    ))
}

fn mac_shortcut_symbols(ctx: &egui::Context) -> bool {
    let id = egui::Id::new("liltmd-mac-shortcut-symbols");
    let installed = fonts::installed_ui_font(ctx);
    if let Some((_, symbols)) = ctx.data(|d| {
        d.get_temp::<(Option<fonts::UiFont>, bool)>(id)
            .filter(|(cached, _)| *cached == installed)
    }) {
        return symbols;
    }
    // Native eframe supplies system fallback fonts; the bundled faces alone
    // don't cover Mac modifiers. Keep all shortcut surfaces consistent.
    let symbols = ctx.fonts_mut(|f| {
        [fonts::ui(), fonts::ui_medium(), fonts::mono()]
            .into_iter()
            .all(|family| f.has_glyphs(&FontId::new(12.0, family), "⌘⇧⌥⌃"))
    });
    if fonts::applied_ui_font(ctx) == installed {
        ctx.data_mut(|d| d.insert_temp(id, (installed, symbols)));
    }
    symbols
}

/// Format only modifier prefixes, leaving keys, ranges and surrounding prose intact.
pub(crate) fn mac_shortcuts(text: &str, names: egui::ModifierNames<'_>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    for (idx, ch) in text.char_indices() {
        if idx < start || !ch.is_ascii_uppercase() || text[..idx].ends_with(char::is_alphanumeric) {
            continue;
        }
        let mut rest = &text[idx..];
        let mut modifiers = egui::Modifiers::NONE;
        while let Some((name, after)) = rest.split_once('+') {
            match name {
                "Ctrl" | "Cmd" | "Command" => modifiers.command = true,
                "Control" => modifiers.ctrl = true,
                "Alt" | "Option" => modifiers.alt = true,
                "Shift" => modifiers.shift = true,
                _ => break,
            }
            rest = after;
        }
        if modifiers.is_none() || rest.is_empty() || rest.starts_with(['+', ' ', '\n', '\t']) {
            continue;
        }
        out.push_str(&text[start..idx]);
        out.push_str(&names.format(&modifiers, true));
        out.push_str(names.concat);
        start = text.len() - rest.len();
    }
    out.push_str(&text[start..]);
    out
}

/// Small keyboard shortcut hint.
pub fn kbd(ui: &mut Ui, theme: &Theme, keys: &str) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let font = FontId::new(fonts::fs(10.5), fonts::ui_medium());
    let keys = localize_shortcuts(ui.ctx(), keys).into_owned();
    let galley = ui.painter().layout_no_wrap(keys, font, p.text_secondary);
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
    reveal_focus(ui, &response);
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

const SETTING_LABEL_TAG: &str = "liltmd.setting-label";

fn setting_context_info(label: &str) -> egui::UiStackInfo {
    egui::UiStackInfo::default().with_tag_value(SETTING_LABEL_TAG, label.to_owned())
}

fn setting_context(ui: &Ui) -> Option<String> {
    ui.stack().iter().find_map(|node| {
        node.tags()
            .get_downcast::<String>(SETTING_LABEL_TAG)
            .cloned()
    })
}

fn reveal_focus(ui: &Ui, response: &Response) {
    if response.gained_focus() {
        ui.scroll_to_rect(response.rect.expand(3.0), None);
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
    let setting = setting_context(ui);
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
        let accessible = match &setting {
            Some(setting) => format!("{setting}: {opt}"),
            None => (*opt).to_owned(),
        };
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::RadioButton,
                resp.enabled(),
                active,
                &accessible,
            )
        });
        reveal_focus(ui, &resp);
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
        let text = localize_shortcuts(&response.ctx, text);
        response.on_hover_text(text.into_owned())
    }
}

fn paint_focus_ring(
    ui: &Ui,
    color: Color32,
    rect: Rect,
    radius: egui::CornerRadius,
    focused: bool,
) {
    if !focused {
        return;
    }
    let stroke = Stroke::new(1.5, color);
    let outside = rect.expand(1.0);
    if ui.clip_rect().contains_rect(outside.expand(1.5)) {
        ui.painter()
            .rect_stroke(outside, radius, stroke, StrokeKind::Outside);
    } else {
        ui.painter()
            .rect_stroke(rect.shrink(0.75), radius, stroke, StrokeKind::Inside);
    }
}

/// Paint a subtle focus ring around `rect` when `focused`.
pub fn focus_ring(ui: &Ui, theme: &Theme, rect: Rect, focused: bool) {
    paint_focus_ring(
        ui,
        theme.palette.accent_text,
        rect,
        theme.radius(theme.metrics.radius_md + 1),
        focused,
    );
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
        let shortcut = localize_shortcuts(ui.ctx(), shortcut);
        ui.painter().text(
            Pos2::new(rect.right() - 10.0 * u, rect.center().y),
            Align2::RIGHT_CENTER,
            shortcut.as_ref(),
            FontId::new(fonts::fs(11.0), fonts::ui()),
            if hovered {
                p.text_primary
            } else {
                p.text_tertiary
            },
        );
    }
    if enabled {
        reveal_focus(ui, &response);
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
    let border = if response.has_focus() {
        Stroke::new(1.5, p.accent_text)
    } else {
        Stroke::new(1.0, p.input_border)
    };
    ui.painter().rect_stroke(
        output.response.rect,
        theme.radius(theme.metrics.radius_md),
        border,
        StrokeKind::Inside,
    );
    reveal_focus(ui, &response);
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
    paint_focus_ring(
        ui,
        p.accent_text,
        rect,
        theme.radius(radius.saturating_add(2)),
        response.has_focus(),
    );
    reveal_focus(ui, &response);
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

fn stepper_decimals(step: f32, value: f32) -> usize {
    for decimals in 0..=3 {
        let factor = 10f32.powi(decimals as i32);
        let step_scaled = step * factor;
        let value_scaled = value * factor;
        if (step_scaled - step_scaled.round()).abs() <= 1e-3
            && (value_scaled - value_scaled.round()).abs() <= 1e-3
        {
            return decimals;
        }
    }
    3
}

fn format_stepper_value(value: f32, step: f32, suffix: &str) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    let decimals = stepper_decimals(step, value);
    let mut text = format!("{value:.decimals$}");
    if decimals > 0 {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        text.clear();
        text.push('0');
    }
    text.push_str(suffix);
    text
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
    let setting = setting_context(ui).unwrap_or_else(|| "value".to_owned());
    let current = format_stepper_value(*value, step, suffix);
    let epsilon = 1e-4_f32.max(step.abs() * 1e-4);
    let plus_enabled = *value < max - epsilon;
    let minus_enabled = *value > min + epsilon;
    let plus_tooltip = format!("Increase {setting} (currently {current})");
    let minus_tooltip = format!("Decrease {setting} (currently {current})");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0 * u;
        let plus = ui
            .add_enabled_ui(plus_enabled, |ui| {
                icon_button_sized(
                    ui,
                    theme,
                    egui_phosphor::regular::PLUS,
                    &plus_tooltip,
                    false,
                    28.0,
                    14.0,
                )
            })
            .inner;
        if plus.clicked() {
            *value = (*value + step).clamp(min, max);
            changed = true;
        }
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(66.0 * u, 28.0 * u), Sense::hover());
        let value_label = format!("{setting}: {current}");
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Label, response.enabled(), &value_label)
        });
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
            current.as_str(),
            FontId::new(fonts::fs(12.0), fonts::mono()),
            p.text_primary,
        );
        let minus = ui
            .add_enabled_ui(minus_enabled, |ui| {
                icon_button_sized(
                    ui,
                    theme,
                    egui_phosphor::regular::MINUS,
                    &minus_tooltip,
                    false,
                    28.0,
                    14.0,
                )
            })
            .inner;
        if minus.clicked() {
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

/// A settings row: label and description on the left, control on the right.
/// Descriptions wrap persistently; when the row is too narrow the control moves
/// below the text and stays aligned to the right edge.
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
    let width = ui.available_width().max(0.0);
    let gutter = 3.0 * u;
    let control_area_w = (width - gutter).max(0.0);
    let label_font = FontId::new(fonts::fs(12.5), fonts::ui_medium());
    let hint_font = FontId::new(fonts::fs(11.0), fonts::ui());
    let label_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), label_font.clone(), p.text_primary)
        .size()
        .x;
    let stacked = setting_row_stacked(width, label_w, control_w + gutter, u);
    let hint_gap = 2.0 * u;
    let label_galley;
    let hint_galley = if hint.is_empty() {
        label_galley = if stacked {
            ui.painter().layout(
                label.to_string(),
                label_font,
                p.text_primary,
                width.max(1.0),
            )
        } else {
            ui.painter()
                .layout_no_wrap(label.to_string(), label_font, p.text_primary)
        };
        None
    } else {
        let wrap_width = if stacked {
            width.max(1.0)
        } else {
            (width - gutter - control_w - 12.0 * u).max(1.0)
        };
        label_galley = if stacked {
            ui.painter()
                .layout(label.to_string(), label_font, p.text_primary, wrap_width)
        } else {
            ui.painter()
                .layout_no_wrap(label.to_string(), label_font, p.text_primary)
        };
        Some(
            ui.painter()
                .layout(hint.to_string(), hint_font, p.text_secondary, wrap_width),
        )
    };
    let label_h = label_galley.size().y;
    let hint_h = hint_galley.as_ref().map_or(0.0, |g| g.size().y);
    let text_h = label_h
        + if hint_galley.is_some() {
            hint_gap + hint_h
        } else {
            0.0
        };
    let control_h = theme.control_height();
    let row_h = if stacked {
        text_h + 6.0 * u + control_h + 2.0 * u
    } else {
        text_h.max(control_h) + 6.0 * u
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, row_h), Sense::hover());
    let text_top = if stacked {
        rect.top()
    } else {
        rect.center().y - text_h / 2.0
    };
    ui.painter().galley(
        Pos2::new(rect.left(), text_top),
        label_galley,
        p.text_primary,
    );
    if let Some(hint_galley) = hint_galley {
        ui.painter().galley(
            Pos2::new(rect.left(), text_top + label_h + hint_gap),
            hint_galley,
            p.text_secondary,
        );
    }
    let child_rect = if stacked {
        Rect::from_min_size(
            Pos2::new(rect.left(), text_top + text_h + 6.0 * u),
            Vec2::new(control_area_w, control_h),
        )
    } else {
        Rect::from_min_size(rect.min, Vec2::new(control_area_w, rect.height()))
    };
    // Unique id scope per row so repeated controls (a segmented "Compact" in two
    // different rows, steppers, switches) never share widget ids. The stack tag
    // scopes the setting name to this row without leaking into sibling rows.
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(child_rect)
            .id_salt(("liltmd-setting-row", label))
            .ui_stack_info(setting_context_info(label))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    add(&mut child);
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
    use egui::os::OperatingSystem::{Mac, Windows};

    #[test]
    fn shortcut_labels_follow_platform_and_preserve_other_text() {
        let cases = [
            ("Ctrl+N", "⌘N"),
            ("Ctrl+Shift+S", "⇧⌘S"),
            ("New document (Ctrl+N)", "New document (⌘N)"),
            ("Ctrl+Tab / Ctrl+Shift+Tab", "⌘Tab / ⇧⌘Tab"),
            ("Alt+1 / Alt+2 / Alt+3", "⌥1 / ⌥2 / ⌥3"),
            ("F11 or Ctrl+Shift+M", "F11 or ⇧⌘M"),
            ("Ctrl+\\", "⌘\\"),
            ("Ctrl+,", "⌘,"),
            ("Ctrl+1…6 / Ctrl+0", "⌘1…6 / ⌘0"),
            ("Shift+Enter", "⇧Enter"),
            (
                "Drag to move, click for block actions, or use Alt+Up/Down",
                "Drag to move, click for block actions, or use ⌥Up/Down",
            ),
            ("Cmd+Shift+Z", "⇧⌘Z"),
            ("Ctrl+Alt+1", "⌥⌘1"),
            ("Control+N", "⌃N"),
            ("MyCtrl+N", "MyCtrl+N"),
            (
                "Shortcuts work while an editor has focus.",
                "Shortcuts work while an editor has focus.",
            ),
            ("Ctrl+", "Ctrl+"),
            ("Control room", "Control room"),
        ];
        let ctx = egui::Context::default();
        ctx.set_os(Windows);
        for (input, macos) in cases {
            assert_eq!(
                localize_shortcuts(&ctx, input),
                input,
                "non-macOS must stay unchanged"
            );
            assert_eq!(
                mac_shortcuts(input, egui::ModifierNames::SYMBOLS),
                macos,
                "macOS {input:?}"
            );
        }
    }

    #[test]
    fn kbd_and_menu_items_localize_command_shortcuts_on_macos() {
        use crate::theme::ResolvedTheme;
        for (os, expected_kbd, expected_menu) in [
            (Windows, "Ctrl+N", "Ctrl+Shift+S"),
            (Mac, "Cmd+N", "Shift+Cmd+S"),
        ] {
            let ctx = egui::Context::default();
            fonts::install(&ctx);
            let theme = Theme::new(ResolvedTheme::Light);
            ctx.set_os(os);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(240.0);
                kbd(ui, &theme, "Ctrl+N");
                kbd(ui, &theme, "Alt+1");
                menu_item(ui, &theme, None, "Save as", Some("Ctrl+Shift+S"), true);
            });
            output.textures_delta.clear();
            let labels: Vec<_> = crate::app::painted_text(&output)
                .map(|t| t.galley.text())
                .collect();
            // Headless egui has no native system font provider. Every displayed
            // shortcut must still be readable with the bundled fonts alone.
            assert!(
                labels.contains(&if os == Mac { "Option+1" } else { "Alt+1" }),
                "{labels:?}"
            );
            ctx.fonts_mut(|f| {
                for family in [fonts::ui(), fonts::ui_medium(), fonts::mono()] {
                    let font = FontId::new(12.0, family);
                    for label in &labels {
                        assert!(
                            f.has_glyphs(&font, label),
                            "missing glyph in {label} in {font:?}"
                        );
                    }
                }
            });
            assert!(labels.contains(&expected_kbd), "{labels:?}");
            assert!(labels.contains(&expected_menu), "{labels:?}");
        }
    }

    #[test]
    fn icon_button_tooltips_localize_shortcuts_on_macos() {
        use crate::theme::ResolvedTheme;
        for (os, expected, unexpected) in [
            (Windows, "New document (Ctrl+N)", "New document (⌘N)"),
            (Mac, "New document (Cmd+N)", "New document (Ctrl+N)"),
        ] {
            let ctx = egui::Context::default();
            fonts::install(&ctx);
            let theme = Theme::new(ResolvedTheme::Light);
            let pointer = Pos2::new(16.0, 16.0);
            let input = |time: f64, moved: bool| egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 200.0))),
                time: Some(time),
                events: if moved {
                    vec![egui::Event::PointerMoved(pointer)]
                } else {
                    Vec::new()
                },
                ..Default::default()
            };
            ctx.set_os(os);
            let mut labels = Vec::new();
            for (frame, time) in [0.0, 1.0, 2.0].into_iter().enumerate() {
                let mut output = ctx.run_ui(input(time, frame == 0), |ui| {
                    icon_button(
                        ui,
                        &theme,
                        egui_phosphor::regular::PLUS,
                        "New document (Ctrl+N)",
                        false,
                    );
                });
                output.textures_delta.clear();
                labels
                    .extend(crate::app::painted_text(&output).map(|t| t.galley.text().to_string()));
            }
            assert!(labels.iter().any(|label| label == expected), "{labels:?}");
            assert!(
                !labels.iter().any(|label| label == unexpected),
                "{labels:?}"
            );
        }
    }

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
    fn input_field_focus_uses_one_inset_stroke_without_shifting_layout() {
        use crate::theme::ResolvedTheme;
        let theme = Theme::new(ResolvedTheme::Light);
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let mut sizes = Vec::new();
        for (focused, expected) in [
            (false, theme.palette.input_border),
            (true, theme.palette.accent_text),
        ] {
            let mut text = String::new();
            let mut output = ctx.run_ui(Default::default(), |ui| {
                input_field(
                    ui,
                    &theme,
                    Id::new("focus-border-input"),
                    &mut text,
                    "Find in document",
                    220.0,
                    focused,
                );
            });
            output.textures_delta.clear();
            let stroked: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.stroke.width > 0.0 => Some(rect),
                    _ => None,
                })
                .collect();
            assert_eq!(
                stroked.len(),
                1,
                "input should paint one border when focused={focused}"
            );
            let field = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Rect(rect) if rect.fill == theme.palette.bg_editor => {
                        Some(rect.rect)
                    }
                    _ => None,
                })
                .expect("input field background");
            assert_eq!(stroked[0].rect, field);
            assert_eq!(stroked[0].stroke_kind, StrokeKind::Inside);
            assert_eq!(stroked[0].stroke.color, expected);
            let painted = output.shapes.iter().fold(Rect::NOTHING, |bounds, shape| {
                bounds.union(shape.shape.visual_bounding_rect())
            });
            assert!(
                field.expand(0.5).contains_rect(painted),
                "focus border must stay inside the field, painted={painted:?}, field={field:?}"
            );
            sizes.push(field.size());
        }
        assert_eq!(sizes[0], sizes[1], "focus must not shift the input layout");
    }

    #[test]
    fn setting_row_shows_descriptions_persistently_and_aligns_controls_right() {
        use crate::theme::ResolvedTheme;
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let u = theme.unit();
        let label = "Wrap long lines in Source";
        let hint =
            "Wrap long lines instead of scrolling horizontally, keeping every paragraph on screen";
        for (width, stacked) in [(340.0, false), (170.0, true)] {
            let mut control = Rect::NOTHING;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                setting_row(ui, &theme, label, hint, switch_width(&theme), |ui| {
                    control = switch(ui, &theme, true, label).rect;
                });
            });
            output.textures_delta.clear();
            let label_shape = crate::app::painted_text(&output)
                .find(|t| t.galley.text() == label)
                .expect("row label");
            let hint_shape = crate::app::painted_text(&output)
                .find(|t| t.galley.text() == hint)
                .expect("description must be visible without hovering");
            let label_rect = label_shape.visual_bounding_rect();
            let hint_rect = hint_shape.visual_bounding_rect();
            assert!(
                !label_rect.intersects(hint_rect) && hint_rect.top() >= label_rect.bottom() - 0.5,
                "description must sit below the label: label={label_rect:?} hint={hint_rect:?}"
            );
            assert!(
                hint_rect.left() >= -0.5 && hint_rect.right() <= width + 0.5,
                "description must wrap inside the row: hint={hint_rect:?} width={width}"
            );
            assert!(
                hint_shape.galley.rows.len() > 1,
                "long description should wrap at {width}px"
            );
            assert!(
                control.right() <= width + 0.5 && control.right() >= width - 4.0 * u,
                "control must keep a neat right edge: control={control:?} width={width}"
            );
            assert!(!control.intersects(hint_rect));
            assert_eq!(
                control.top() >= hint_rect.bottom() - 0.5,
                stacked,
                "stacking at width={width}: control={control:?} hint={hint_rect:?}"
            );
        }
    }

    #[test]
    fn stepper_keeps_decimal_precision_disables_limits_and_names_its_setting() {
        use crate::theme::ResolvedTheme;
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        ctx.enable_accesskit();
        let theme = Theme::new(ResolvedTheme::Light);
        let run = |initial: f32| {
            let mut value = initial;
            let mut changed = false;
            let mut output = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(400.0);
                setting_row(ui, &theme, "Editor size", "", stepper_width(&theme), |ui| {
                    changed = stepper(ui, &theme, &mut value, 11.0, 22.0, 0.5, "px");
                });
            });
            output.textures_delta.clear();
            let texts: Vec<_> = crate::app::painted_text(&output)
                .map(|t| t.galley.text().to_string())
                .collect();
            let update = output
                .platform_output
                .accesskit_update
                .as_ref()
                .expect("accesskit update")
                .clone();
            (texts, update, value, changed)
        };

        let (texts, update, value, changed) = run(14.5);
        assert!(texts.iter().any(|t| t == "14.5px"), "{texts:?}");
        assert_eq!(value, 14.5);
        assert!(!changed);
        let button_disabled = |update: &egui::accesskit::TreeUpdate, verb: &str, current: &str| {
            update
                .nodes
                .iter()
                .map(|(_, node)| node)
                .find(|node| {
                    node.role() == egui::accesskit::Role::Button
                        && node.label().is_some_and(|label| {
                            label.contains(verb)
                                && label.contains("Editor size")
                                && label.contains(current)
                        })
                })
                .unwrap_or_else(|| panic!("missing accessible {verb} button at {current}"))
                .is_disabled()
        };
        assert!(!button_disabled(&update, "Increase", "14.5px"));
        assert!(!button_disabled(&update, "Decrease", "14.5px"));

        let (_, update, _, _) = run(22.0);
        assert!(button_disabled(&update, "Increase", "22px"));
        assert!(!button_disabled(&update, "Decrease", "22px"));
        let (_, update, _, _) = run(11.0);
        assert!(!button_disabled(&update, "Increase", "11px"));
        assert!(button_disabled(&update, "Decrease", "11px"));
    }

    #[test]
    fn segmented_names_include_setting_context_without_leaking_between_rows() {
        use crate::theme::ResolvedTheme;
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        ctx.enable_accesskit();
        let theme = Theme::new(ResolvedTheme::Light);
        let options = ["Compact", "Regular", "Roomy"];
        let width = 180.0;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(520.0);
            setting_row(ui, &theme, "Interface density", "", width, |ui| {
                segmented(ui, &theme, &options, 0);
            });
            setting_row(ui, &theme, "Density", "", width, |ui| {
                segmented(ui, &theme, &options, 1);
            });
            segmented(ui, &theme, &options, 2);
        });
        output.textures_delta.clear();
        let update = output
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        let labels: Vec<_> = update
            .nodes
            .iter()
            .map(|(_, node)| node)
            .filter(|node| node.role() == egui::accesskit::Role::RadioButton)
            .filter_map(|node| node.label().map(str::to_owned))
            .collect();
        for option in options {
            assert!(
                labels.contains(&format!("Interface density: {option}")),
                "missing Interface density option in {labels:?}"
            );
            assert!(
                labels.contains(&format!("Density: {option}")),
                "missing Density option in {labels:?}"
            );
            assert!(
                labels.contains(&option.to_owned()),
                "non-settings segmented option lost its plain name in {labels:?}"
            );
        }
        assert_eq!(
            labels.iter().filter(|l| l.as_str() == "Compact").count(),
            1,
            "setting context must not leak outside its row: {labels:?}"
        );
    }

    #[test]
    fn focused_setting_control_ring_stays_visible_at_row_edge() {
        use crate::theme::ResolvedTheme;
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let width = 240.0;
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 100.0))),
            events: vec![egui::Event::Key {
                key: egui::Key::Tab,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_width(width);
            setting_row(ui, &theme, "Word wrap", "", switch_width(&theme), |ui| {
                switch(ui, &theme, false, "Word wrap");
            });
        });
        output.textures_delta.clear();
        let ring = output
            .shapes
            .iter()
            .find(|shape| match &shape.shape {
                egui::Shape::Rect(rect) => {
                    rect.stroke.color == theme.palette.accent_text
                        && (rect.stroke.width - 1.5).abs() < 0.01
                }
                _ => false,
            })
            .expect("focused switch ring");
        let painted = ring.shape.visual_bounding_rect();
        assert!(
            ring.clip_rect.contains_rect(painted),
            "focus ring is clipped: painted={painted:?} clip={:?}",
            ring.clip_rect
        );
    }

    #[test]
    fn focusing_an_offscreen_setting_row_scrolls_it_into_view() {
        use crate::theme::ResolvedTheme;
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let labels = ["First row", "Second row", "Third row", "Fourth row"];
        let offset = std::cell::Cell::new(0.0_f32);
        let focused = std::cell::Cell::new(None::<&str>);
        let frame = |events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(300.0, 60.0))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(300.0);
                    let out = egui::ScrollArea::vertical()
                        .id_salt("focus-scroll")
                        .max_height(48.0)
                        .show(ui, |ui| {
                            for label in labels {
                                setting_row(
                                    ui,
                                    &theme,
                                    label,
                                    "A description that wraps onto another line at this width",
                                    switch_width(&theme),
                                    |ui| {
                                        let response = switch(ui, &theme, false, label);
                                        if response.has_focus() {
                                            focused.set(Some(label));
                                        }
                                    },
                                );
                            }
                        });
                    offset.set(out.state.offset().y);
                },
            );
            output.textures_delta.clear();
        };
        frame(Vec::new());
        assert_eq!(offset.get(), 0.0);
        let tab = || egui::Event::Key {
            key: egui::Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        for _ in 0..labels.len() {
            frame(vec![tab()]);
        }
        assert_eq!(focused.get(), Some("Fourth row"));
        assert!(
            offset.get() > 0.0,
            "focus should scroll the offscreen row into view"
        );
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

    #[test]
    fn shortcut_localization_borrows_when_no_rewrite_is_needed() {
        let ctx = egui::Context::default();
        ctx.set_os(Windows);
        assert!(matches!(
            localize_shortcuts(&ctx, "Find (Ctrl+F)"),
            Cow::Borrowed("Find (Ctrl+F)")
        ));
        assert!(matches!(
            localize_shortcuts(&ctx, "Plain label"),
            Cow::Borrowed("Plain label")
        ));
    }

    #[test]
    fn mac_shortcut_glyph_probe_is_cached_and_invalidated_by_font_install() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        ctx.set_os(Mac);
        assert_eq!(localize_shortcuts(&ctx, "Ctrl+N").as_ref(), "Cmd+N");
        let id = egui::Id::new("liltmd-mac-shortcut-symbols");
        let cached = ctx
            .data(|d| d.get_temp::<(Option<fonts::UiFont>, bool)>(id))
            .expect("glyph probe cached");
        assert_eq!(cached.0, Some(fonts::UiFont::Geist));
        assert_eq!(localize_shortcuts(&ctx, "Ctrl+N").as_ref(), "Cmd+N");
        let cached = ctx
            .data(|d| d.get_temp::<(Option<fonts::UiFont>, bool)>(id))
            .expect("glyph probe reused");
        assert_eq!(cached.0, Some(fonts::UiFont::Geist));
        fonts::install_with_ui_font(&ctx, fonts::UiFont::FiraSans);
        let mut output = ctx.run_ui(Default::default(), |_| {});
        output.textures_delta.clear();
        assert_eq!(
            localize_shortcuts(&ctx, "Ctrl+Shift+S").as_ref(),
            "Shift+Cmd+S"
        );
        let cached = ctx
            .data(|d| d.get_temp::<(Option<fonts::UiFont>, bool)>(id))
            .expect("glyph probe cached");
        assert_eq!(cached.0, Some(fonts::UiFont::FiraSans));
    }
}
