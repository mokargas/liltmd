//! Bundled typography for LiltMD.
//!
//! The app ships its own fonts so it looks identical on Windows, macOS and
//! Linux: Fira Sans for interface chrome, Spectral for long-form reading and
//! IBM Plex Mono for code and source editing. All three are licensed under the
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

/// Install all bundled fonts and named families on the egui context.
pub fn install(ctx: &Context) {
    let mut defs = FontDefinitions::default();

    let mut add = |name: &str, bytes: &'static [u8]| {
        defs.font_data
            .insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    };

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

    let mut register = |family_name: &str, primary: &str, fallbacks: &[String]| {
        let mut list = vec![primary.to_string()];
        for f in fallbacks {
            if !list.contains(f) {
                list.push(f.clone());
            }
        }
        defs.families.insert(family(family_name), list);
    };

    register(UI_FAMILY, "fira-regular", &prop_fallbacks);
    register(UI_MEDIUM, "fira-medium", &prop_fallbacks);
    register(UI_SEMIBOLD, "fira-semibold", &prop_fallbacks);
    register(UI_BOLD, "fira-bold", &prop_fallbacks);
    register(UI_ITALIC, "fira-italic", &prop_fallbacks);

    register(DOC_SERIF, "spectral-regular", &prop_fallbacks);
    register(DOC_SERIF_MEDIUM, "spectral-medium", &prop_fallbacks);
    register(DOC_SERIF_SEMIBOLD, "spectral-semibold", &prop_fallbacks);
    register(DOC_SERIF_BOLD, "spectral-bold", &prop_fallbacks);
    register(DOC_SERIF_ITALIC, "spectral-italic", &prop_fallbacks);
    register(
        DOC_SERIF_BOLD_ITALIC,
        "spectral-bold-italic",
        &prop_fallbacks,
    );

    register(DOC_SANS, "fira-regular", &prop_fallbacks);
    register(DOC_SANS_MEDIUM, "fira-medium", &prop_fallbacks);
    register(DOC_SANS_SEMIBOLD, "fira-semibold", &prop_fallbacks);
    register(DOC_SANS_BOLD, "fira-bold", &prop_fallbacks);
    register(DOC_SANS_ITALIC, "fira-italic", &prop_fallbacks);
    register(DOC_SANS_BOLD_ITALIC, "fira-bold", &prop_fallbacks);

    register(MONO_FAMILY, "plexmono-regular", &mono_fallbacks);
    register(MONO_MEDIUM, "plexmono-medium", &mono_fallbacks);
    register(MONO_SEMIBOLD, "plexmono-semibold", &mono_fallbacks);
    register(MONO_BOLD, "plexmono-bold", &mono_fallbacks);
    register(MONO_ITALIC, "plexmono-italic", &mono_fallbacks);

    // Make Fira Sans the default proportional family and IBM Plex Mono the
    // default monospace family so stock egui widgets inherit the design.
    defs.families.insert(FontFamily::Proportional, {
        let mut list = vec!["fira-regular".to_string()];
        for f in &prop_fallbacks {
            if !list.contains(f) {
                list.push(f.clone());
            }
        }
        list
    });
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
    // Keep the regular icon family last in the named families so ordinary
    // Latin text never resolves to a blank glyph.
    for (family_name, primary) in [
        (UI_FAMILY, "fira-regular"),
        (UI_MEDIUM, "fira-medium"),
        (UI_SEMIBOLD, "fira-semibold"),
        (UI_BOLD, "fira-bold"),
        (UI_ITALIC, "fira-italic"),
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
        (DOC_SANS_BOLD_ITALIC, "fira-bold-italic"),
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
    defs.families.insert(FontFamily::Proportional, {
        let mut list = vec!["fira-regular".to_string()];
        for f in &prop_fallbacks {
            if !list.contains(f) {
                list.push(f.clone());
            }
        }
        if !list.iter().any(|n| n == "phosphor") {
            list.push("phosphor".into());
        }
        list
    });

    ctx.set_fonts(defs);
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
