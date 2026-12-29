//! Bundled typography for LiltMD.
//!
//! The app ships its own fonts so it looks identical on Windows, macOS and
//! Linux: Geist, Source Sans 3 or Fira Sans for controls, Spectral by default for reading and
//! IBM Plex Mono for code and source editing. All are licensed under the
//! SIL Open Font License 1.1 (see `assets/fonts/OFL-*.txt`).

use eframe::egui::{Context, FontData, FontDefinitions, FontFamily};
#[cfg(not(test))]
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

pub const UI_FAMILY: &str = "liltmd-ui";
pub const UI_MEDIUM: &str = "liltmd-ui-medium";
pub const UI_SEMIBOLD: &str = "liltmd-ui-semibold";
pub const UI_BOLD: &str = "liltmd-ui-bold";
pub const UI_ITALIC: &str = "liltmd-ui-italic";

pub const DOC_SERIF: &str = "liltmd-doc-serif";
pub const DOC_SERIF_MEDIUM: &str = "liltmd-doc-serif-medium";
pub const DOC_SERIF_SEMIBOLD: &str = "liltmd-doc-serif-semibold";
pub const DOC_SERIF_BOLD: &str = "liltmd-doc-serif-bold";
pub const DOC_SERIF_ITALIC: &str = "liltmd-doc-serif-italic";
pub const DOC_SERIF_BOLD_ITALIC: &str = "liltmd-doc-serif-bold-italic";

pub const DOC_SANS: &str = "liltmd-doc-sans";
pub const DOC_SANS_MEDIUM: &str = "liltmd-doc-sans-medium";
pub const DOC_SANS_SEMIBOLD: &str = "liltmd-doc-sans-semibold";
pub const DOC_SANS_BOLD: &str = "liltmd-doc-sans-bold";
pub const DOC_SANS_ITALIC: &str = "liltmd-doc-sans-italic";
pub const DOC_SANS_BOLD_ITALIC: &str = "liltmd-doc-sans-bold-italic";

pub const DOC_GEIST: &str = "liltmd-doc-geist";
pub const DOC_GEIST_MEDIUM: &str = "liltmd-doc-geist-medium";
pub const DOC_GEIST_SEMIBOLD: &str = "liltmd-doc-geist-semibold";
pub const DOC_GEIST_BOLD: &str = "liltmd-doc-geist-bold";
pub const DOC_GEIST_ITALIC: &str = "liltmd-doc-geist-italic";

pub const MONO_FAMILY: &str = "liltmd-mono";
pub const MONO_MEDIUM: &str = "liltmd-mono-medium";
pub const MONO_SEMIBOLD: &str = "liltmd-mono-semibold";
pub const MONO_BOLD: &str = "liltmd-mono-bold";
pub const MONO_ITALIC: &str = "liltmd-mono-italic";

pub fn family(name: &str) -> FontFamily {
    FontFamily::Name(name.into())
}

pub fn ui() -> FontFamily {
    family(UI_FAMILY)
}
pub fn ui_medium() -> FontFamily {
    family(UI_MEDIUM)
}
pub fn ui_semibold() -> FontFamily {
    family(UI_SEMIBOLD)
}
pub fn ui_bold() -> FontFamily {
    family(UI_BOLD)
}
pub fn ui_italic() -> FontFamily {
    family(UI_ITALIC)
}
pub fn mono() -> FontFamily {
    family(MONO_FAMILY)
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum UiFont {
    #[default]
    Geist,
    SourceSans3,
    FiraSans,
}

#[cfg(test)]
pub fn install(ctx: &Context) {
    install_with_ui_font(ctx, UiFont::default());
}

fn installed_font_id() -> eframe::egui::Id {
    eframe::egui::Id::new("liltmd-installed-ui-font")
}

pub(crate) fn installed_ui_font(ctx: &Context) -> Option<UiFont> {
    ctx.data(|d| d.get_temp::<UiFont>(installed_font_id()))
}

pub(crate) fn applied_ui_font(ctx: &Context) -> Option<UiFont> {
    ctx.fonts(|f| {
        f.definitions()
            .families
            .get(&ui())
            .and_then(|families| families.first())
            .and_then(|name| match name.as_str() {
                "geist-regular" => Some(UiFont::Geist),
                "source-regular" => Some(UiFont::SourceSans3),
                "fira-regular" => Some(UiFont::FiraSans),
                _ => None,
            })
    })
}

pub fn install_with_ui_font(ctx: &Context, ui_font: UiFont) {
    let _ = try_install_with_ui_font(ctx, ui_font);
}

fn try_install_with_ui_font(ctx: &Context, ui_font: UiFont) -> bool {
    if installed_ui_font(ctx) == Some(ui_font) {
        return false;
    }
    let mut defs = FontDefinitions::default();

    let mut add = |name: &str, bytes: &'static [u8]| {
        defs.font_data
            .insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    };

    // Geist and Fira Sans are also document faces, independent of the UI.
    add(
        "geist-regular",
        include_bytes!("../../../assets/fonts/Geist-Regular.ttf"),
    );
    add(
        "geist-medium",
        include_bytes!("../../../assets/fonts/Geist-Medium.ttf"),
    );
    add(
        "geist-semibold",
        include_bytes!("../../../assets/fonts/Geist-SemiBold.ttf"),
    );
    add(
        "geist-bold",
        include_bytes!("../../../assets/fonts/Geist-Bold.ttf"),
    );
    add(
        "geist-italic",
        include_bytes!("../../../assets/fonts/Geist-Italic.ttf"),
    );
    if ui_font == UiFont::SourceSans3 {
        add(
            "source-regular",
            include_bytes!("../../../assets/fonts/SourceSans3-Regular.ttf"),
        );
        add(
            "source-medium",
            include_bytes!("../../../assets/fonts/SourceSans3-Medium.ttf"),
        );
        add(
            "source-semibold",
            include_bytes!("../../../assets/fonts/SourceSans3-Semibold.ttf"),
        );
        add(
            "source-bold",
            include_bytes!("../../../assets/fonts/SourceSans3-Bold.ttf"),
        );
        add(
            "source-italic",
            include_bytes!("../../../assets/fonts/SourceSans3-It.ttf"),
        );
    }
    add(
        "fira-regular",
        include_bytes!("../../../assets/fonts/FiraSans-Regular.ttf"),
    );
    add(
        "fira-medium",
        include_bytes!("../../../assets/fonts/FiraSans-Medium.ttf"),
    );
    add(
        "fira-semibold",
        include_bytes!("../../../assets/fonts/FiraSans-SemiBold.ttf"),
    );
    add(
        "fira-bold",
        include_bytes!("../../../assets/fonts/FiraSans-Bold.ttf"),
    );
    add(
        "fira-italic",
        include_bytes!("../../../assets/fonts/FiraSans-Italic.ttf"),
    );
    add(
        "fira-medium-italic",
        include_bytes!("../../../assets/fonts/FiraSans-MediumItalic.ttf"),
    );

    add(
        "spectral-regular",
        include_bytes!("../../../assets/fonts/Spectral-Regular.ttf"),
    );
    add(
        "spectral-medium",
        include_bytes!("../../../assets/fonts/Spectral-Medium.ttf"),
    );
    add(
        "spectral-semibold",
        include_bytes!("../../../assets/fonts/Spectral-SemiBold.ttf"),
    );
    add(
        "spectral-bold",
        include_bytes!("../../../assets/fonts/Spectral-Bold.ttf"),
    );
    add(
        "spectral-italic",
        include_bytes!("../../../assets/fonts/Spectral-Italic.ttf"),
    );
    add(
        "spectral-bold-italic",
        include_bytes!("../../../assets/fonts/Spectral-BoldItalic.ttf"),
    );

    add(
        "plexmono-regular",
        include_bytes!("../../../assets/fonts/IBMPlexMono-Regular.ttf"),
    );
    add(
        "plexmono-medium",
        include_bytes!("../../../assets/fonts/IBMPlexMono-Medium.ttf"),
    );
    add(
        "plexmono-semibold",
        include_bytes!("../../../assets/fonts/IBMPlexMono-SemiBold.ttf"),
    );
    add(
        "plexmono-bold",
        include_bytes!("../../../assets/fonts/IBMPlexMono-Bold.ttf"),
    );
    add(
        "plexmono-italic",
        include_bytes!("../../../assets/fonts/IBMPlexMono-Italic.ttf"),
    );

    // Fallback chain: egui's bundled emoji/icon fonts plus system font
    // fallback (provided by eframe's `system_fonts` feature) for scripts not
    // covered by the bundled Latin fonts (CJK, Arabic, Devanagari, ...).
    let default_prop = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = defs
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    let mut prop_fallbacks: Vec<String> = default_prop
        .into_iter()
        .filter(|n| n != "Ubuntu-Light" && n != "Hack")
        .collect();
    prop_fallbacks.push("fira-regular".into());
    let mut mono_fallbacks: Vec<String> =
        default_mono.into_iter().filter(|n| n != "Hack").collect();
    mono_fallbacks.push("plexmono-regular".into());

    defs.families.insert(FontFamily::Monospace, {
        let mut list = vec!["plexmono-regular".to_string()];
        for f in &mono_fallbacks {
            if !list.contains(f) {
                list.push(f.clone());
            }
        }
        list
    });

    // Phosphor icon font (regular weight) as its own family and as a fallback
    // for proportional text so icons can be mixed into labels.
    egui_phosphor::add_to_fonts(&mut defs, egui_phosphor::Variant::Regular);
    let [regular, medium, semibold, bold, italic] = match ui_font {
        UiFont::Geist => [
            "geist-regular",
            "geist-medium",
            "geist-semibold",
            "geist-bold",
            "geist-italic",
        ],
        UiFont::SourceSans3 => [
            "source-regular",
            "source-medium",
            "source-semibold",
            "source-bold",
            "source-italic",
        ],
        UiFont::FiraSans => [
            "fira-regular",
            "fira-medium",
            "fira-semibold",
            "fira-bold",
            "fira-italic",
        ],
    };
    // Keep the regular icon family last in the named families so ordinary
    // Latin text never resolves to a blank glyph.
    for (family_name, primary) in [
        (UI_FAMILY, regular),
        (UI_MEDIUM, medium),
        (UI_SEMIBOLD, semibold),
        (UI_BOLD, bold),
        (UI_ITALIC, italic),
        (DOC_SERIF, "spectral-regular"),
        (DOC_SERIF_MEDIUM, "spectral-medium"),
        (DOC_SERIF_SEMIBOLD, "spectral-semibold"),
        (DOC_SERIF_BOLD, "spectral-bold"),
        (DOC_SERIF_ITALIC, "spectral-italic"),
        (DOC_SERIF_BOLD_ITALIC, "spectral-bold-italic"),
        (DOC_SANS, "fira-regular"),
        (DOC_SANS_MEDIUM, "fira-medium"),
        (DOC_SANS_SEMIBOLD, "fira-semibold"),
        (DOC_SANS_BOLD, "fira-bold"),
        (DOC_SANS_ITALIC, "fira-italic"),
        (DOC_SANS_BOLD_ITALIC, "fira-medium-italic"),
        (DOC_GEIST, "geist-regular"),
        (DOC_GEIST_MEDIUM, "geist-medium"),
        (DOC_GEIST_SEMIBOLD, "geist-semibold"),
        (DOC_GEIST_BOLD, "geist-bold"),
        (DOC_GEIST_ITALIC, "geist-italic"),
        (MONO_FAMILY, "plexmono-regular"),
        (MONO_MEDIUM, "plexmono-medium"),
        (MONO_SEMIBOLD, "plexmono-semibold"),
        (MONO_BOLD, "plexmono-bold"),
        (MONO_ITALIC, "plexmono-italic"),
    ] {
        let mut list = vec![primary.to_string()];
        for f in &prop_fallbacks {
            if !list.contains(f) {
                list.push(f.clone());
            }
        }
        if !list.iter().any(|n| n == "phosphor") {
            list.push("phosphor".into());
        }
        defs.families.insert(family(family_name), list);
    }
    defs.families
        .insert(FontFamily::Proportional, defs.families[&ui()].clone());

    ctx.set_fonts(defs);
    ctx.data_mut(|d| d.insert_temp(installed_font_id(), ui_font));
    true
}

// ---------------------------------------------------------------------------
// Interface scale
// ---------------------------------------------------------------------------

#[cfg(not(test))]
static UI_SCALE_BITS: AtomicU32 = AtomicU32::new(1000);

// Parallel headless tests each run their own UI thread and theme.
#[cfg(test)]
thread_local! {
    static UI_SCALE_BITS: std::cell::Cell<u32> = const { std::cell::Cell::new(1000) };
}

/// Set the interface scale (1.0 = 100%). Called by `Theme::apply_global`.
pub fn set_ui_scale(scale: f32) {
    let s = scale.clamp(0.7, 1.6);
    let bits = (s * 1000.0).round() as u32;
    #[cfg(not(test))]
    UI_SCALE_BITS.store(bits, Ordering::Relaxed);
    #[cfg(test)]
    UI_SCALE_BITS.set(bits);
}

/// Current interface scale factor.
pub fn ui_scale() -> f32 {
    #[cfg(not(test))]
    let bits = UI_SCALE_BITS.load(Ordering::Relaxed);
    #[cfg(test)]
    let bits = UI_SCALE_BITS.get();
    bits as f32 / 1000.0
}

/// Scale a designed font size (in points) by the interface scale. Document
/// typography is not passed through this helper; it has its own size setting.
pub fn fs(base: f32) -> f32 {
    base * ui_scale()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_registers_document_faces_and_only_the_selected_interface_extras() {
        for (ui_font, selected) in [
            (
                UiFont::Geist,
                [
                    "geist-regular",
                    "geist-medium",
                    "geist-semibold",
                    "geist-bold",
                    "geist-italic",
                ],
            ),
            (
                UiFont::SourceSans3,
                [
                    "source-regular",
                    "source-medium",
                    "source-semibold",
                    "source-bold",
                    "source-italic",
                ],
            ),
            (
                UiFont::FiraSans,
                [
                    "fira-regular",
                    "fira-medium",
                    "fira-semibold",
                    "fira-bold",
                    "fira-italic",
                ],
            ),
        ] {
            let ctx = Context::default();
            assert!(try_install_with_ui_font(&ctx, ui_font));
            let names: Vec<String> =
                ctx.fonts_mut(|fonts| fonts.definitions().font_data.keys().cloned().collect());
            for name in selected {
                assert!(names.iter().any(|n| n == name), "{ui_font:?}: {name}");
            }
            if ui_font != UiFont::SourceSans3 {
                assert!(
                    !names.iter().any(|n| n.starts_with("source-")),
                    "{ui_font:?}: {names:?}"
                );
            }
            for required in [
                "geist-regular",
                "geist-medium",
                "geist-semibold",
                "geist-bold",
                "geist-italic",
                "spectral-regular",
                "spectral-bold-italic",
                "fira-regular",
                "fira-medium-italic",
                "plexmono-regular",
                "plexmono-italic",
                "phosphor",
            ] {
                assert!(
                    names.iter().any(|n| n == required),
                    "{ui_font:?}: missing {required}"
                );
            }
            let families = ctx.fonts_mut(|fonts| fonts.definitions().families.clone());
            for (family, faces) in &families {
                assert!(
                    names.contains(&faces[0]),
                    "{family:?}: missing {}",
                    faces[0]
                );
            }
            let ui_family = families
                .get(&ui())
                .unwrap_or_else(|| panic!("{ui_font:?}: missing UI family"));
            assert!(families
                .get(&family(DOC_SERIF_BOLD_ITALIC))
                .is_some_and(|list| list.iter().any(|n| n == "spectral-bold-italic")));
            assert!(ui_family.iter().any(|n| n == "phosphor"));
        }
    }

    #[test]
    fn reinstalling_the_same_ui_font_is_skipped_and_switches_still_apply() {
        let ctx = Context::default();
        assert!(try_install_with_ui_font(&ctx, UiFont::Geist));
        assert_eq!(installed_ui_font(&ctx), Some(UiFont::Geist));
        assert!(!try_install_with_ui_font(&ctx, UiFont::Geist));
        assert!(try_install_with_ui_font(&ctx, UiFont::FiraSans));
        assert_eq!(installed_ui_font(&ctx), Some(UiFont::FiraSans));
        assert!(!try_install_with_ui_font(&ctx, UiFont::FiraSans));
        assert!(try_install_with_ui_font(&ctx, UiFont::Geist));
    }
}
