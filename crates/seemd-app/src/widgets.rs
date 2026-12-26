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
    let p = &theme.palette;
    let u = theme.unit();
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size * u), Sense::click());
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let bg = if active {
        if pressed {
            p.accent_pressed
        } else if hovered {
            p.accent_hover
        } else {
            p.accent_soft
        }
    } else if pressed {
        p.bg_active
    } else if hovered {
        p.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    let fg = if !enabled {
        p.text_disabled
    } else if active {
        if hovered || pressed {
            p.text_on_accent
        } else {
            p.accent_text
        }
    } else if hovered || response.has_focus() {
        p.text_primary
    } else {
        p.text_secondary
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, theme.radius(theme.metrics.radius_sm + 1), bg);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(0.5),
            theme.radius(theme.metrics.radius_sm + 1),
            Stroke::new(1.0, p.accent),
            StrokeKind::Inside,
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        phosphor(icon_size),
        fg,
    );
    if response.hovered() && !tooltip.is_empty() {
        response.on_hover_text(tooltip)
    } else {
        response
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
        p.text_on_accent
    } else {
        p.danger
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, theme.radius(theme.metrics.radius_sm + 1), bg);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(0.5),
            theme.radius(theme.metrics.radius_sm + 1),
            Stroke::new(1.0, p.accent),
            StrokeKind::Inside,
        );
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        phosphor(icon_size),
        fg,
    );
    if response.hovered() && !tooltip.is_empty() {
        response.on_hover_text(tooltip)
    } else {
        response
    }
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
    let p = &theme.palette;
    let u = theme.unit();
    let enabled = ui.is_enabled();
    let font = FontId::new(fonts::fs(12.5), fonts::ui_medium());
    let galley = label.map(|l| {
        ui.painter()
            .layout_no_wrap(l.to_string(), font.clone(), p.text_primary)
    });
    let text_w = galley.as_ref().map(|g| g.size().x).unwrap_or(0.0);
    let height = theme.control_height();
    let width = if label.is_some() {
        (11.0 + 18.0 + 6.0 + 11.0) * u + text_w
    } else {
        34.0 * u
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    let hovered = enabled && response.hovered();
    let pressed = enabled && response.is_pointer_button_down_on();
    let bg = if active {
        if pressed {
            p.accent_pressed
        } else if hovered {
            p.accent_hover
        } else {
            p.accent_soft
        }
    } else if pressed {
        p.bg_active
    } else if hovered {
        p.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    let fg = if !enabled {
        p.text_disabled
    } else if active {
        if hovered || pressed {
            p.text_on_accent
        } else {
            p.accent_text
        }
    } else if hovered || response.has_focus() {
        p.text_primary
    } else {
        p.text_secondary
    };
    let painter = ui.painter();
    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, theme.radius(theme.metrics.radius_sm + 1), bg);
    }
    if response.has_focus() {
        painter.rect_stroke(
            rect.shrink(0.5),
            theme.radius(theme.metrics.radius_sm + 1),
            Stroke::new(1.0, p.accent),
            StrokeKind::Inside,
        );
    }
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
        let color = if active && (hovered || pressed) {
            p.text_on_accent
        } else {
            fg
        };
        painter.galley(pos, galley, color);
    } else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            icon,
            phosphor(19.0),
            fg,
        );
    }
    if response.hovered() && !tooltip.is_empty() {
        response.on_hover_text(tooltip)
    } else {
        response
    }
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
    let font = FontId::new(fonts::fs(13.0), fonts::ui_medium());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, p.text_primary);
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
    let radius = theme.radius(theme.metrics.radius_sm + 1);
    let (bg, fg, border) = match kind {
        ButtonKind::Primary => {
            let bg = if !enabled {
                p.border_strong
            } else if pressed {
                p.accent_pressed
            } else if hovered {
                p.accent_hover
            } else {
                p.accent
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
        ButtonKind::Ghost => {
            let bg = if pressed {
                p.bg_active
            } else if hovered {
                p.bg_hover
            } else {
                Color32::TRANSPARENT
            };
            let fg = if !enabled {
                p.text_disabled
            } else if hovered || response.has_focus() {
                p.text_primary
            } else {
                p.text_secondary
            };
            (bg, fg, Color32::TRANSPARENT)
        }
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
                p.text_on_accent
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
    if response.has_focus() {
        painter.rect_stroke(
            rect.expand(1.5),
            radius,
            Stroke::new(1.5, p.accent),
            StrokeKind::Outside,
        );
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
    let font = FontId::new(
        fonts::fs(12.0),
        if active {
            fonts::ui_semibold()
        } else {
            fonts::ui_medium()
        },
    );
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), p.text_primary);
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
    let radius = theme.radius(theme.metrics.radius_lg + 2);
    ui.painter().rect_filled(rect, radius, bg);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        radius,
        Stroke::new(1.0, if active { p.accent } else { p.border_strong }),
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
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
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

/// Segmented control. Returns `Some(index)` when the selection changed.
pub fn segmented(ui: &mut Ui, theme: &Theme, options: &[&str], selected: usize) -> Option<usize> {
    let p = &theme.palette;
    let u = theme.unit();
    let font = FontId::new(fonts::fs(12.0), fonts::ui_medium());
    let mut widths = Vec::with_capacity(options.len());
    for opt in options {
        widths.push(
            ui.painter()
                .layout_no_wrap(opt.to_string(), font.clone(), p.text_primary)
                .size()
                .x
                + 22.0 * u,
        );
    }
    let total: f32 = widths.iter().sum::<f32>() + 4.0 * u;
    let height = theme.control_height();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total, height), Sense::hover());
    ui.painter()
        .rect_filled(rect, theme.radius(theme.metrics.radius_md + 1), p.bg_app);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        theme.radius(theme.metrics.radius_md + 1),
        Stroke::new(1.0, p.border_strong),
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
        let resp = ui.interact(seg, ui.id().with(("seg", i, opt)), Sense::click());
        let active = i == selected;
        if active {
            ui.painter()
                .rect_filled(seg, theme.radius(theme.metrics.radius_md), p.bg_elevated);
            ui.painter().rect_stroke(
                seg.shrink(0.5),
                theme.radius(theme.metrics.radius_md),
                Stroke::new(1.0, p.border_strong),
                StrokeKind::Inside,
            );
        } else if resp.hovered() {
            ui.painter()
                .rect_filled(seg, theme.radius(theme.metrics.radius_md), p.bg_hover);
        }
        let color = if active {
            p.text_primary
        } else {
            p.text_secondary
        };
        let galley = ui.painter().layout_no_wrap(
            opt.to_string(),
            FontId::new(
                fonts::fs(12.0),
                if active {
                    fonts::ui_semibold()
                } else {
                    fonts::ui_medium()
                },
            ),
            color,
        );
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
            theme.radius(theme.metrics.radius_sm),
            Stroke::new(1.5, theme.palette.accent),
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
    let width = ui.available_width().max(180.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0 * u), Sense::click());
    let hovered = enabled && response.hovered();
    if hovered {
        ui.painter()
            .rect_filled(rect, theme.radius(theme.metrics.radius_sm + 1), p.bg_hover);
    }
    let fg = if !enabled {
        p.text_disabled
    } else if hovered {
        p.text_primary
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
            p.text_tertiary,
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
        .stroke(Stroke::new(1.0, p.border_strong))
        .corner_radius(theme.radius(theme.metrics.radius_sm + 1))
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
        })
        .inner;
    let response = output.response.response;
    if request_focus {
        response.request_focus();
    }
    response
}

/// A compact toggle switch. Returns the response; click toggles `on`.
pub fn switch(ui: &mut Ui, theme: &Theme, on: bool) -> Response {
    let p = &theme.palette;
    let u = theme.unit();
    let enabled = ui.is_enabled();
    let w = 40.0 * u;
    let h = 22.0 * u;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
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
    ui.painter().circle_filled(
        Pos2::new(knob_x, rect.center().y),
        h / 2.0 - 3.0 * u,
        if enabled {
            Color32::from_rgb(0xFC, 0xFA, 0xF7)
        } else {
            p.text_disabled
        },
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(1.5),
            radius + 2,
            Stroke::new(1.5, p.accent),
            StrokeKind::Outside,
        );
    }
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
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

/// A settings row: label on the left, control on the right.
pub fn setting_row(ui: &mut Ui, theme: &Theme, label: &str, hint: &str, add: impl FnOnce(&mut Ui)) {
    let p = &theme.palette;
    let u = theme.unit();
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 38.0 * u), Sense::hover());
    ui.painter().text(
        Pos2::new(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(fonts::fs(12.5), fonts::ui_medium()),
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
            .id_salt(("seemd-setting-row", label))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    add(&mut child);
}

/// Paint an app-mark tile (used in welcome/about).
pub fn brand_mark(ui: &mut Ui, theme: &Theme, size: f32) -> Response {
    let p = &theme.palette;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter()
        .rect_filled(rect, theme.radius((size * 0.26) as u8), p.accent);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        "S",
        FontId::new(size * 0.6, fonts::family(fonts::DOC_SERIF_SEMIBOLD)),
        p.text_on_accent,
    );
    response
}
