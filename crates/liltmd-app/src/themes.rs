//! Theme families and user-provided themes.
//!
//! LiltMD ships a default warm-paper pair plus a small set of well-known
//! palettes (Solarized, Gruvbox, Nord, Catppuccin, Tokyo Night, GitHub) and
//! can load any number of custom themes from JSON files in
//! `<data dir>/themes/`. A theme file describes a handful of base colours;
//! the full [`Palette`] and syntax palette are derived from them so custom
//! themes stay coherent without listing forty tokens.

use std::fs;
use std::path::{Path, PathBuf};

use eframe::egui::Color32;
use serde::{Deserialize, Serialize};

use crate::theme::{Palette, ResolvedTheme, SyntaxPalette, Theme};

/// Base colours describing one theme. Colours are `#RRGGBB` strings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeSpec {
    pub name: String,
    pub dark: bool,
    /// Window / chrome background behind panels.
    pub bg_app: String,
    /// Side panels, tab strip, toolbar, status bar.
    pub bg_panel: String,
    /// Document surface.
    pub bg_editor: String,
    /// Menus, popups, cards, windows.
    pub bg_elevated: String,
    /// Primary text colour.
    pub text: String,
    /// Secondary text and resting icons.
    pub muted: String,
    /// Accent (buttons, focus, caret, links, bullets).
    pub accent: String,
    /// Hairlines and borders.
    pub border: String,
    /// Code and math card background.
    pub code_bg: String,
}

impl Default for ThemeSpec {
    fn default() -> Self {
        Self {
            name: "Custom".into(),
            dark: false,
            bg_app: "#F1EEE8".into(),
            bg_panel: "#F4F1EC".into(),
            bg_editor: "#FCFBF8".into(),
            bg_elevated: "#FFFFFF".into(),
            text: "#26231F".into(),
            muted: "#564F46".into(),
            accent: "#559271".into(),
            border: "#E0DACE".into(),
            code_bg: "#F3F0E9".into(),
        }
    }
}

/// A selectable theme family: an id used in config plus a display label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeFamily {
    pub id: &'static str,
    pub label: &'static str,
}

pub const BUILTIN_FAMILIES: &[ThemeFamily] = &[
    ThemeFamily {
        id: "liltmd",
        label: "LiltMD",
    },
    ThemeFamily {
        id: "solarized",
        label: "Solarized",
    },
    ThemeFamily {
        id: "gruvbox",
        label: "Gruvbox",
    },
    ThemeFamily {
        id: "nord",
        label: "Nord",
    },
    ThemeFamily {
        id: "catppuccin",
        label: "Catppuccin",
    },
    ThemeFamily {
        id: "tokyo-night",
        label: "Tokyo Night",
    },
    ThemeFamily {
        id: "github",
        label: "GitHub",
    },
];

/// Normalised id for a custom theme name (used in `Config::theme_family`).
pub fn custom_theme_id(name: &str) -> String {
    let mut id = String::from("custom:");
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            id.push(ch.to_ascii_lowercase());
        } else if ch.is_whitespace() || ch == '-' || ch == '_' {
            id.push('-');
        }
    }
    while id.contains("--") {
        id = id.replace("--", "-");
    }
    id
}

/// Directory where custom theme files live.
pub fn themes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("themes")
}

/// Load every `*.json` file in `dir`. Each file may hold one spec or an array
/// of specs. Invalid files are skipped (and reported in the returned list).
pub fn load_custom_themes(dir: &Path) -> (Vec<ThemeSpec>, Vec<String>) {
    let mut out = Vec::new();
    let mut errors = Vec::new();
    // A missing themes folder is normal (no custom themes yet); create it so
    // the Settings "Open themes folder" button always lands somewhere valid.
    if !dir.exists() {
        let _ = fs::create_dir_all(dir);
        return (out, errors);
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return (out, errors);
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("json"))
                .unwrap_or(false)
        })
        .collect();
    paths.sort();
    for path in paths {
        let Ok(bytes) = fs::read(&path) else { continue };
        let parsed: Result<serde_json::Value, _> = serde_json::from_slice(&bytes);
        match parsed {
            Ok(serde_json::Value::Array(items)) => {
                for item in items {
                    match serde_json::from_value::<ThemeSpec>(item) {
                        Ok(spec) if valid_spec(&spec) => out.push(spec),
                        Ok(_) => {
                            errors.push(format!("{}: missing or invalid colours", path.display()))
                        }
                        Err(e) => errors.push(format!("{}: {e}", path.display())),
                    }
                }
            }
            Ok(value) => match serde_json::from_value::<ThemeSpec>(value) {
                Ok(spec) if valid_spec(&spec) => out.push(spec),
                Ok(_) => errors.push(format!("{}: missing or invalid colours", path.display())),
                Err(e) => errors.push(format!("{}: {e}", path.display())),
            },
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    (out, errors)
}

fn valid_spec(spec: &ThemeSpec) -> bool {
    !spec.name.trim().is_empty()
        && [
            &spec.bg_app,
            &spec.bg_panel,
            &spec.bg_editor,
            &spec.bg_elevated,
            &spec.text,
            &spec.muted,
            &spec.accent,
            &spec.border,
            &spec.code_bg,
        ]
        .iter()
        .all(|c| parse_hex(c).is_some())
}

/// Built-in light and dark spec for a family id, if it is one of the shipped
/// palette sets (the default "liltmd" family is handled separately).
pub fn builtin_spec(family: &str, dark: bool) -> Option<ThemeSpec> {
    let (light, dark_spec) = match family {
        "solarized" => (
            spec(
                "Solarized Light",
                false,
                "#EEE8D5",
                "#EEE8D5",
                "#FDF6E3",
                "#FFFBF0",
                "#586E75",
                "#657B83",
                "#268BD2",
                "#D9CFB5",
                "#F5EFDC",
            ),
            spec(
                "Solarized Dark",
                true,
                "#001F27",
                "#073642",
                "#002B36",
                "#0A3D4A",
                "#93A1A1",
                "#839496",
                "#268BD2",
                "#0F4A57",
                "#00252F",
            ),
        ),
        "gruvbox" => (
            spec(
                "Gruvbox Light",
                false,
                "#F2E5BC",
                "#F2E5BC",
                "#FBF1C7",
                "#FFFBEB",
                "#3C3836",
                "#665C54",
                "#AF3A03",
                "#D5C4A1",
                "#F2E5BC",
            ),
            spec(
                "Gruvbox Dark",
                true,
                "#1D2021",
                "#282828",
                "#282828",
                "#3C3836",
                "#EBDBB2",
                "#A89984",
                "#FE8019",
                "#504945",
                "#1D2021",
            ),
        ),
        "nord" => (
            spec(
                "Nord Light",
                false,
                "#E5E9F0",
                "#E5E9F0",
                "#F4F6FA",
                "#FFFFFF",
                "#2E3440",
                "#4C566A",
                "#5E81AC",
                "#C8D0DE",
                "#E9EDF4",
            ),
            spec(
                "Nord Dark",
                true,
                "#242933",
                "#2E3440",
                "#2E3440",
                "#3B4252",
                "#ECEFF4",
                "#A9B3C4",
                "#88C0D0",
                "#434C5E",
                "#272C36",
            ),
        ),
        "catppuccin" => (
            spec(
                "Catppuccin Latte",
                false,
                "#E6E9EF",
                "#E6E9EF",
                "#EFF1F5",
                "#FFFFFF",
                "#4C4F69",
                "#5C5F77",
                "#8839EF",
                "#CCD0DA",
                "#E6E9EF",
            ),
            spec(
                "Catppuccin Mocha",
                true,
                "#181825",
                "#1E1E2E",
                "#1E1E2E",
                "#313244",
                "#CDD6F4",
                "#A6ADC8",
                "#CBA6F7",
                "#45475A",
                "#181825",
            ),
        ),
        "tokyo-night" => (
            spec(
                "Tokyo Night Day",
                false,
                "#D8DAE3",
                "#D8DAE3",
                "#E6E7ED",
                "#FFFFFF",
                "#3760BF",
                "#6172B0",
                "#2E7DE9",
                "#C4C8DA",
                "#D8DAE3",
            ),
            spec(
                "Tokyo Night",
                true,
                "#16161E",
                "#1A1B26",
                "#1A1B26",
                "#24283B",
                "#C0CAF5",
                "#9AA5CE",
                "#7AA2F7",
                "#3B4261",
                "#16161E",
            ),
        ),
        "github" => (
            spec(
                "GitHub Light",
                false,
                "#F6F8FA",
                "#F6F8FA",
                "#FFFFFF",
                "#FFFFFF",
                "#1F2328",
                "#59636E",
                "#0969DA",
                "#D0D7DE",
                "#F6F8FA",
            ),
            spec(
                "GitHub Dark",
                true,
                "#010409",
                "#161B22",
                "#0D1117",
                "#1C2128",
                "#E6EDF3",
                "#9198A1",
                "#58A6FF",
                "#30363D",
                "#161B22",
            ),
        ),
        _ => return None,
    };
    Some(if dark { dark_spec } else { light })
}

#[allow(clippy::too_many_arguments)]
fn spec(
    name: &str,
    dark: bool,
    bg_app: &str,
    bg_panel: &str,
    bg_editor: &str,
    bg_elevated: &str,
    text: &str,
    muted: &str,
    accent: &str,
    border: &str,
    code_bg: &str,
) -> ThemeSpec {
    ThemeSpec {
        name: name.into(),
        dark,
        bg_app: bg_app.into(),
        bg_panel: bg_panel.into(),
        bg_editor: bg_editor.into(),
        bg_elevated: bg_elevated.into(),
        text: text.into(),
        muted: muted.into(),
        accent: accent.into(),
        border: border.into(),
        code_bg: code_bg.into(),
    }
}

/// Display label for a family id (falls back to the custom theme's name).
pub fn family_label(family: &str, custom: &[ThemeSpec]) -> String {
    if let Some(f) = BUILTIN_FAMILIES.iter().find(|f| f.id == family) {
        return f.label.to_string();
    }
    if let Some(spec) = custom.iter().find(|s| custom_theme_id(&s.name) == family) {
        return spec.name.clone();
    }
    family.to_string()
}

/// Resolve a family id to a full theme. Custom theme files with the same
/// family prefix override the built-in look for their `dark` flag.
pub fn build_family_theme(resolved: ResolvedTheme, family: &str, custom: &[ThemeSpec]) -> Theme {
    let dark = resolved.is_dark();
    if family == "liltmd" {
        return Theme::new(resolved);
    }
    // Custom themes take precedence over built-ins when names match. A
    // custom theme carries its own `dark` flag and applies in either mode;
    // the resolved theme follows the spec so egui's dark/light state matches.
    if let Some(spec) = custom
        .iter()
        .find(|s| custom_theme_id(&s.name) == family || s.name.eq_ignore_ascii_case(family))
    {
        return theme_from_spec(spec, spec.dark);
    }
    if let Some(spec) = builtin_spec(family, dark) {
        return theme_from_spec(&spec, dark);
    }
    // Unknown family: fall back to the default palette, preserving dark mode.
    Theme::new(resolved)
}

/// Build a theme from a bare spec (light or dark as described by the spec).
pub fn theme_from_spec(spec: &ThemeSpec, dark: bool) -> Theme {
    let palette = palette_from_spec(spec);
    let syntax = SyntaxPalette::from_palette(&palette);
    Theme {
        resolved: if dark {
            ResolvedTheme::Dark
        } else {
            ResolvedTheme::Light
        },
        palette,
        syntax,
        metrics: crate::theme::Metrics::new(),
        chrome_scale: 1.0,
    }
}

/// Swatch colours (light bg, light accent, dark bg, dark accent) for the
/// theme picker.
pub fn family_swatches(family: &str, custom: &[ThemeSpec]) -> (Color32, Color32, Color32, Color32) {
    let get = |dark: bool| -> (Color32, Color32) {
        if family == "liltmd" {
            let p = Palette::for_theme(if dark {
                ResolvedTheme::Dark
            } else {
                ResolvedTheme::Light
            });
            return (p.bg_editor, p.accent_fill);
        }
        let custom_spec = custom
            .iter()
            .find(|s| custom_theme_id(&s.name) == family)
            .cloned();
        if let Some(s) = custom_spec {
            // Custom themes define a single look; show it on the side it is.
            if s.dark == dark {
                return (
                    parse_hex(&s.bg_editor).unwrap_or(Color32::GRAY),
                    parse_hex(&s.accent).unwrap_or(Color32::GRAY),
                );
            }
            if s.dark {
                return (
                    Color32::from_rgb(0x22, 0x20, 0x1D),
                    parse_hex(&s.accent).unwrap_or(Color32::GRAY),
                );
            }
        }
        let spec = builtin_spec(family, dark);
        match spec {
            Some(s) => (
                parse_hex(&s.bg_editor).unwrap_or(Color32::GRAY),
                parse_hex(&s.accent).unwrap_or(Color32::GRAY),
            ),
            None => {
                let p = Palette::for_theme(if dark {
                    ResolvedTheme::Dark
                } else {
                    ResolvedTheme::Light
                });
                (p.bg_editor, p.accent_fill)
            }
        }
    };
    let (lb, la) = get(false);
    let (db, da) = get(true);
    (lb, la, db, da)
}

/// All selectable families: built-ins followed by custom theme names.
pub fn family_list(custom: &[ThemeSpec]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = BUILTIN_FAMILIES
        .iter()
        .map(|f| (f.id.to_string(), f.label.to_string()))
        .collect();
    for spec in custom {
        let id = custom_theme_id(&spec.name);
        if !out.iter().any(|(existing, _)| existing == &id) {
            out.push((id, spec.name.clone()));
        }
    }
    out
}

/// Convert a resolved palette into a spec (used by "save current theme").
pub fn spec_from_palette(name: &str, dark: bool, p: &Palette) -> ThemeSpec {
    let hex = |c: Color32| format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b());
    ThemeSpec {
        name: name.to_string(),
        dark,
        bg_app: hex(p.bg_app),
        bg_panel: hex(p.bg_panel),
        bg_editor: hex(p.bg_editor),
        bg_elevated: hex(p.bg_elevated),
        text: hex(p.text_primary),
        muted: hex(p.text_secondary),
        accent: hex(p.accent),
        border: hex(p.border_subtle),
        code_bg: hex(p.code_bg),
    }
}

/// Write a spec to `<dir>/<file>.json`. Returns the written path.
pub fn save_theme_file(dir: &Path, file_stem: &str, spec: &ThemeSpec) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let safe: String = file_stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let path = dir.join(format!("{safe}.json"));
    let json = serde_json::to_vec_pretty(spec).map_err(std::io::Error::other)?;
    fs::write(&path, json)?;
    Ok(path)
}

// ---------------------------------------------------------------------------
// Colour derivation
// ---------------------------------------------------------------------------

fn parse_hex(s: &str) -> Option<Color32> {
    let t = s.trim().trim_start_matches('#');
    if t.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&t[0..2], 16).ok()?;
    let g = u8::from_str_radix(&t[2..4], 16).ok()?;
    let b = u8::from_str_radix(&t[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(
        (c.r() as u16 * a as u16 / 255) as u8,
        (c.g() as u16 * a as u16 / 255) as u8,
        (c.b() as u16 * a as u16 / 255) as u8,
        a,
    )
}

fn luminance(c: Color32) -> f32 {
    let lin = |v: u8| -> f32 {
        let s = v as f32 / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

const WHITE: Color32 = Color32::from_rgb(255, 255, 255);
const BLACK: Color32 = Color32::from_rgb(0, 0, 0);

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a) + 0.05, luminance(b) + 0.05);
    a.max(b) / a.min(b)
}

// Preserve the theme hue, moving toward black or white only as far as needed.
fn readable_at_least(
    mut color: Color32,
    ink: Color32,
    surfaces: &[Color32],
    min_ratio: f32,
) -> Color32 {
    let start = color;
    for step in 1..=20 {
        if surfaces.iter().all(|&bg| contrast(color, bg) >= min_ratio) {
            break;
        }
        color = mix(start, ink, step as f32 / 20.0);
    }
    color
}

fn readable(color: Color32, ink: Color32, surfaces: &[Color32]) -> Color32 {
    readable_at_least(color, ink, surfaces, 4.5)
}

/// Derive the full semantic palette from a `ThemeSpec`.
pub fn palette_from_spec(spec: &ThemeSpec) -> Palette {
    let d = spec.dark;
    let fallback = if d { Palette::dark() } else { Palette::light() };
    let (
        Some(bg_app),
        Some(bg_panel),
        Some(bg_editor),
        Some(bg_elevated),
        Some(text),
        Some(muted),
        Some(accent),
        Some(border),
        Some(code_bg),
    ) = (
        parse_hex(&spec.bg_app),
        parse_hex(&spec.bg_panel),
        parse_hex(&spec.bg_editor),
        parse_hex(&spec.bg_elevated),
        parse_hex(&spec.text),
        parse_hex(&spec.muted),
        parse_hex(&spec.accent),
        parse_hex(&spec.border),
        parse_hex(&spec.code_bg),
    )
    else {
        return fallback;
    };

    let toward_bg = |c: Color32, t: f32| mix(c, bg_panel, t);
    let ink = Color32::from_rgb(0x1A, 0x14, 0x10);
    let text_on_accent = if contrast(WHITE, accent) >= 4.5 {
        WHITE
    } else if contrast(ink, accent) >= 4.5 {
        ink
    } else {
        BLACK
    };
    let success = if d {
        Color32::from_rgb(0x87, 0xB0, 0x8B)
    } else {
        Color32::from_rgb(0x3F, 0x6B, 0x46)
    };
    let warning = if d {
        Color32::from_rgb(0xD8, 0xA8, 0x5C)
    } else {
        Color32::from_rgb(0x8A, 0x5A, 0x12)
    };
    let danger = if d {
        Color32::from_rgb(0xE2, 0x7C, 0x66)
    } else {
        Color32::from_rgb(0xA0, 0x3A, 0x2C)
    };
    // State fills move away from the label, independent of the window mode.
    let target = if text_on_accent == WHITE {
        BLACK
    } else {
        WHITE
    };
    let accent_hover = mix(accent, target, 0.12);
    let accent_pressed = mix(accent, target, 0.24);
    let accent_soft = mix(bg_panel, accent, if d { 0.20 } else { 0.13 });
    let surfaces = [bg_app, bg_editor, bg_panel, bg_elevated];
    let strong = if d { WHITE } else { BLACK };
    let danger_soft = mix(bg_editor, danger, 0.12);
    let danger = readable(danger, strong, &[danger_soft]);
    let accent_text = readable(
        mix(accent, text, 0.22),
        strong,
        &[bg_panel, bg_editor, bg_elevated, accent_soft],
    );
    let bg_selected = mix(bg_editor, accent, if d { 0.18 } else { 0.13 });
    let selection = readable_at_least(mix(bg_editor, accent, 0.65), strong, &[bg_editor], 3.0);
    let selection_ink = if contrast(WHITE, selection) >= 4.5 {
        WHITE
    } else {
        BLACK
    };
    let border_strong = mix(border, text, if d { 0.18 } else { 0.24 });
    let input_border = if d {
        readable_at_least(border_strong, strong, &[bg_elevated, bg_editor], 3.0)
    } else {
        border_strong
    };

    Palette {
        is_dark: d,
        bg_app,
        bg_panel,
        bg_editor,
        bg_elevated,
        bg_subtle: mix(bg_editor, text, if d { 0.05 } else { 0.04 }),
        bg_hover: mix(bg_panel, text, if d { 0.08 } else { 0.07 }),
        bg_active: mix(bg_panel, text, if d { 0.14 } else { 0.13 }),
        bg_selected,
        text_primary: text,
        text_secondary: readable(muted, strong, &surfaces),
        text_tertiary: readable(toward_bg(muted, 0.34), strong, &surfaces),
        text_disabled: toward_bg(muted, 0.56),
        text_on_accent,
        text_on_danger: fallback.text_on_danger,
        border_subtle: border,
        border_strong,
        input_border,
        accent,
        accent_fill: accent,
        accent_hover,
        accent_pressed,
        accent_soft,
        accent_text,
        link: accent_text,
        selection,
        selection_text: readable(text, selection_ink, &[selection]),
        caret: accent,
        code_bg,
        code_border: border,
        quote_bar: mix(accent, border, 0.55),
        table_header: mix(bg_editor, text, if d { 0.06 } else { 0.035 }),
        table_border: border,
        success,
        warning,
        warning_soft: mix(bg_editor, warning, 0.14),
        danger,
        danger_soft,
        shadow: if d {
            alpha(BLACK, 0x66)
        } else {
            alpha(mix(text, BLACK, 0.3), 0x2A)
        },
        overlay: if d {
            alpha(BLACK, 0x80)
        } else {
            alpha(text, 0x33)
        },
        scrollbar: alpha(muted, if d { 0x2B } else { 0x3C }),
        scrollbar_hover: alpha(muted, if d { 0x59 } else { 0x70 }),
        math_bg: mix(bg_editor, code_bg, 0.6),
        mermaid_bg: mix(bg_editor, code_bg, 0.6),
        mark_bg: mix(bg_editor, warning, if d { 0.32 } else { 0.42 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selectable_themes_resolve_to_distinct_light_and_dark_palettes() {
        for mode in [ResolvedTheme::Light, ResolvedTheme::Dark] {
            let mut palettes = Vec::new();
            for (id, _) in family_list(&[]) {
                let p = build_family_theme(mode, &id, &[]).palette;
                assert_eq!(p.is_dark, mode.is_dark(), "{id}");
                assert!(!palettes.contains(&p), "duplicate palette: {id} {mode:?}");
                palettes.push(p);
            }
        }
    }

    #[test]
    fn dark_input_borders_meet_three_to_one_for_builtin_and_custom_themes() {
        for family in BUILTIN_FAMILIES {
            let p = build_family_theme(ResolvedTheme::Dark, family.id, &[]).palette;
            for surface in [p.bg_elevated, p.bg_editor] {
                let ratio = contrast(p.input_border, surface);
                assert!(ratio >= 3.0, "{} {surface:?}: {ratio}:1", family.id);
            }
        }
        let custom = spec(
            "Dim", true, "#101010", "#151515", "#181818", "#202020", "#E0E0E0", "#909090",
            "#E08060", "#1A1A1A", "#0C0C0C",
        );
        let p = palette_from_spec(&custom);
        for surface in [p.bg_elevated, p.bg_editor] {
            let ratio = contrast(p.input_border, surface);
            assert!(ratio >= 3.0, "custom dark {surface:?}: {ratio}:1");
        }
    }

    #[test]
    fn selection_contrast_in_builtin_themes() {
        let ctx = eframe::egui::Context::default();
        for family in BUILTIN_FAMILIES {
            for mode in [ResolvedTheme::Light, ResolvedTheme::Dark] {
                let theme = build_family_theme(mode, family.id, &[]);
                theme.apply_global(&ctx, &Default::default());
                for v in [&ctx.global_style().visuals, &theme.editor_visuals()] {
                    let fill = v.selection.bg_fill;
                    let text = contrast(v.selection.stroke.color, fill);
                    let highlight = contrast(fill, theme.palette.bg_editor);
                    assert!(
                        text >= 4.5 && highlight >= 3.0,
                        "{} {mode:?}: text {text}:1, highlight {highlight}:1",
                        family.id
                    );
                }
            }
        }
    }

    #[test]
    fn primary_button_contrast_meets_aa_in_all_builtin_states() {
        for family in BUILTIN_FAMILIES {
            for mode in [ResolvedTheme::Light, ResolvedTheme::Dark] {
                let p = build_family_theme(mode, family.id, &[]).palette;
                let fg = luminance(p.text_on_accent) + 0.05;
                for fill in [p.accent, p.accent_fill, p.accent_hover, p.accent_pressed] {
                    let bg = luminance(fill) + 0.05;
                    let ratio = fg.max(bg) / fg.min(bg);
                    assert!(ratio >= 4.5, "{} {mode:?} {fill:?}: {ratio}:1", family.id);
                }
            }
        }
    }

    #[test]
    fn control_label_contrast_in_builtin_themes() {
        for family in BUILTIN_FAMILIES {
            for mode in [ResolvedTheme::Light, ResolvedTheme::Dark] {
                let p = build_family_theme(mode, family.id, &[]).palette;
                for (fg, bg) in [
                    (p.accent_text, p.accent_soft),
                    (p.text_on_danger, p.danger),
                    (p.danger, p.danger_soft),
                    (p.text_secondary, p.bg_app),
                    (p.text_secondary, p.bg_panel),
                    (p.text_secondary, p.bg_elevated),
                    (p.text_tertiary, p.bg_editor),
                ] {
                    let ratio = contrast(fg, bg);
                    assert!(
                        ratio >= 4.5,
                        "{} {mode:?} {fg:?} on {bg:?}: {ratio}:1",
                        family.id
                    );
                }
            }
        }
    }

    #[test]
    fn family_theme_uses_builtin_spec_and_falls_back() {
        let t = build_family_theme(ResolvedTheme::Dark, "gruvbox", &[]);
        assert!(t.is_dark());
        assert_eq!(t.palette.bg_editor, parse_hex("#282828").unwrap());
        // Unknown family falls back to the default palette.
        let fb = build_family_theme(ResolvedTheme::Light, "does-not-exist", &[]);
        assert_eq!(fb.palette, Palette::light());
    }

    #[test]
    fn custom_theme_round_trip_through_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut spec = spec(
            "Ocean Breeze",
            false,
            "#EAF3F7",
            "#E3EEF4",
            "#F7FBFD",
            "#FFFFFF",
            "#173042",
            "#3E5C6E",
            "#0E7C86",
            "#C5D9E3",
            "#EDF5F9",
        );
        save_theme_file(dir.path(), "ocean-breeze", &spec).unwrap();
        let (loaded, errors) = load_custom_themes(dir.path());
        assert!(errors.is_empty());
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0], spec);
        let id = custom_theme_id("Ocean Breeze");
        let t = build_family_theme(ResolvedTheme::Light, &id, &loaded);
        assert_eq!(t.palette.bg_editor, Color32::from_rgb(247, 251, 253));
        assert_eq!(t.palette.bg_panel, Color32::from_rgb(227, 238, 244));
        assert_eq!(t.palette.text_primary, Color32::from_rgb(23, 48, 66));
        assert_eq!(t.palette.accent, Color32::from_rgb(14, 124, 134));
        // A file with an invalid colour is skipped with an error.
        spec.accent = "notacolor".into();
        fs::write(
            dir.path().join("bad.json"),
            serde_json::to_vec(&spec).unwrap(),
        )
        .unwrap();
        let (loaded2, errors2) = load_custom_themes(dir.path());
        assert_eq!(loaded2, loaded);
        assert_eq!(errors2.len(), 1);
        assert!(errors2[0].contains("bad.json"));
    }

    #[test]
    fn family_list_includes_custom_themes_without_duplicates() {
        let custom = [
            spec_from_palette("Ocean", false, &Palette::light()),
            spec_from_palette("Ocean", true, &Palette::dark()),
        ];
        let list = family_list(&custom);
        assert_eq!(
            list.iter().filter(|(id, _)| id == "custom:ocean").count(),
            1
        );
    }

    #[test]
    fn spec_from_palette_renders_valid_hex() {
        let p = Palette::dark();
        let spec = spec_from_palette("Snapshot", true, &p);
        assert!(spec.dark);
        assert!(valid_spec(&spec));
        let back = palette_from_spec(&spec);
        assert_eq!(back.bg_editor, p.bg_editor);
        assert_eq!(back.accent, p.accent);
    }
}
