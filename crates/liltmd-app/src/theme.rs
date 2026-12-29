//! LiltMD's design system: warm paper surfaces, ink typography and a restrained
//! sage green accent. Light and dark themes are designed independently rather
//! than inverted from one another. Every colour, size and radius used by the
//! application comes from the tokens in this module.

use eframe::egui::{
    self, Color32, Context, CornerRadius, FontFamily, FontId, Stroke, TextStyle, Visuals,
};

use crate::fonts;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System",
            ThemeMode::Light => "Light",
            ThemeMode::Dark => "Dark",
        }
    }

    pub fn all() -> [ThemeMode; 3] {
        [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedTheme {
    Light,
    Dark,
}

impl ResolvedTheme {
    pub fn is_dark(self) -> bool {
        matches!(self, ResolvedTheme::Dark)
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(
        (r as u16 * a as u16 / 255) as u8,
        (g as u16 * a as u16 / 255) as u8,
        (b as u16 * a as u16 / 255) as u8,
        a,
    )
}

/// Semantic colour tokens for one resolved theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub is_dark: bool,
    /// Window / application chrome behind panels.
    pub bg_app: Color32,
    /// Side panels, toolbars, tab strips.
    pub bg_panel: Color32,
    /// Document surface.
    pub bg_editor: Color32,
    /// Popups, menus, cards.
    pub bg_elevated: Color32,
    /// Slightly recessed surface inside the editor (code, table headers).
    pub bg_subtle: Color32,
    pub bg_hover: Color32,
    pub bg_active: Color32,
    pub bg_selected: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_tertiary: Color32,
    pub text_disabled: Color32,
    pub text_on_accent: Color32,
    pub text_on_danger: Color32,
    pub border_subtle: Color32,
    pub border_strong: Color32,
    /// Border for text inputs; at least 3:1 against elevated and editor surfaces.
    pub input_border: Color32,
    pub accent: Color32,
    /// Primary button fill can be softer than thin accent marks.
    pub accent_fill: Color32,
    pub accent_hover: Color32,
    pub accent_pressed: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub link: Color32,
    pub selection: Color32,
    pub selection_text: Color32,
    pub caret: Color32,
    pub code_bg: Color32,
    pub code_border: Color32,
    pub quote_bar: Color32,
    pub table_header: Color32,
    pub table_border: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub shadow: Color32,
    pub overlay: Color32,
    pub scrollbar: Color32,
    pub scrollbar_hover: Color32,
    pub math_bg: Color32,
    pub mermaid_bg: Color32,
    pub mark_bg: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            is_dark: false,
            bg_app: rgb(0xF1, 0xEE, 0xE8),
            bg_panel: rgb(0xF4, 0xF1, 0xEC),
            bg_editor: rgb(0xFC, 0xFB, 0xF8),
            bg_elevated: rgb(0xFF, 0xFF, 0xFF),
            bg_subtle: rgb(0xF4, 0xF1, 0xEA),
            bg_hover: rgb(0xE7, 0xE1, 0xD5),
            bg_active: rgb(0xD9, 0xD2, 0xC3),
            bg_selected: rgb(0xDA, 0xF2, 0xE3),
            text_primary: rgb(0x26, 0x23, 0x1F),
            text_secondary: rgb(0x56, 0x4F, 0x46),
            text_tertiary: rgb(0x6F, 0x68, 0x5C),
            text_disabled: rgb(0xA8, 0xA1, 0x94),
            text_on_accent: rgb(0x08, 0x15, 0x0E),
            text_on_danger: rgb(0xFF, 0xFF, 0xFF),
            border_subtle: rgb(0xE0, 0xDA, 0xCE),
            border_strong: rgb(0x94, 0x8A, 0x76),
            input_border: rgb(0x94, 0x8A, 0x76),
            accent: rgb(0x55, 0x92, 0x71),
            accent_fill: rgb(0xA2, 0xDC, 0xBB),
            accent_hover: rgb(0x8E, 0xCB, 0xA8),
            accent_pressed: rgb(0x7C, 0xBD, 0x99),
            accent_soft: rgb(0xD0, 0xEE, 0xDC),
            accent_text: rgb(0x21, 0x56, 0x3C),
            link: rgb(0x27, 0x63, 0x45),
            selection: rgb(0x62, 0x9B, 0x7B),
            selection_text: rgb(0x08, 0x15, 0x0E),
            caret: rgb(0x34, 0x6E, 0x50),
            code_bg: rgb(0xF3, 0xF0, 0xE9),
            code_border: rgb(0xE4, 0xDE, 0xD2),
            quote_bar: rgb(0x98, 0xD4, 0xB2),
            table_header: rgb(0xF5, 0xF2, 0xEC),
            table_border: rgb(0xE2, 0xDC, 0xD1),
            success: rgb(0x4C, 0x76, 0x50),
            warning: rgb(0x9A, 0x6B, 0x1C),
            warning_soft: rgb(0xFA, 0xF0, 0xDB),
            danger: rgb(0xA9, 0x3A, 0x2A),
            danger_soft: rgb(0xFA, 0xE8, 0xE3),
            shadow: rgba(0x2A, 0x24, 0x1C, 0x26),
            overlay: rgba(0x2A, 0x27, 0x23, 0x38),
            scrollbar: rgba(0x69, 0x62, 0x59, 0x33),
            scrollbar_hover: rgba(0x69, 0x62, 0x59, 0x66),
            math_bg: rgb(0xF7, 0xF4, 0xEE),
            mermaid_bg: rgb(0xF7, 0xF4, 0xEE),
            mark_bg: rgb(0xF8, 0xE3, 0xA8),
        }
    }

    pub fn dark() -> Self {
        Self {
            is_dark: true,
            bg_app: rgb(0x16, 0x15, 0x13),
            bg_panel: rgb(0x1C, 0x1A, 0x18),
            bg_editor: rgb(0x20, 0x1E, 0x1B),
            bg_elevated: rgb(0x2A, 0x27, 0x24),
            bg_subtle: rgb(0x27, 0x24, 0x21),
            bg_hover: rgb(0x2E, 0x2A, 0x26),
            bg_active: rgb(0x39, 0x34, 0x2E),
            bg_selected: rgb(0x20, 0x33, 0x28),
            text_primary: rgb(0xEC, 0xE6, 0xDB),
            text_secondary: rgb(0xA7, 0x9F, 0x93),
            text_tertiary: rgb(0x99, 0x91, 0x85),
            text_disabled: rgb(0x56, 0x50, 0x49),
            text_on_accent: rgb(0x08, 0x15, 0x0E),
            text_on_danger: rgb(0x1B, 0x12, 0x0D),
            border_subtle: rgb(0x2E, 0x2A, 0x25),
            border_strong: rgb(0x63, 0x5A, 0x4E),
            input_border: rgb(0x8A, 0x80, 0x72),
            accent: rgb(0x98, 0xD4, 0xB2),
            accent_fill: rgb(0x98, 0xD4, 0xB2),
            accent_hover: rgb(0xB1, 0xE2, 0xC5),
            accent_pressed: rgb(0xBE, 0xEA, 0xD0),
            accent_soft: rgb(0x24, 0x3B, 0x2E),
            accent_text: rgb(0xB1, 0xE2, 0xC5),
            link: rgb(0xA2, 0xDC, 0xBB),
            selection: rgb(0x45, 0x73, 0x5A),
            selection_text: rgb(0xF5, 0xF0, 0xE8),
            caret: rgb(0x98, 0xD4, 0xB2),
            code_bg: rgb(0x1A, 0x18, 0x16),
            code_border: rgb(0x35, 0x30, 0x2B),
            quote_bar: rgb(0x45, 0x73, 0x5A),
            table_header: rgb(0x27, 0x24, 0x21),
            table_border: rgb(0x38, 0x33, 0x2D),
            success: rgb(0x87, 0xB0, 0x8B),
            warning: rgb(0xD8, 0xA8, 0x5C),
            warning_soft: rgb(0x36, 0x2C, 0x1C),
            danger: rgb(0xE2, 0x7C, 0x66),
            danger_soft: rgb(0x3B, 0x23, 0x1E),
            shadow: rgba(0x00, 0x00, 0x00, 0x66),
            overlay: rgba(0x08, 0x07, 0x06, 0x80),
            scrollbar: rgba(0xEC, 0xE6, 0xDB, 0x26),
            scrollbar_hover: rgba(0xEC, 0xE6, 0xDB, 0x55),
            math_bg: rgb(0x26, 0x23, 0x20),
            mermaid_bg: rgb(0x26, 0x23, 0x20),
            mark_bg: rgb(0x5A, 0x49, 0x1F),
        }
    }

    pub fn for_theme(theme: ResolvedTheme) -> Self {
        match theme {
            ResolvedTheme::Light => Self::light(),
            ResolvedTheme::Dark => Self::dark(),
        }
    }
}

/// Syntax highlighting colours derived from the theme palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyntaxPalette {
    pub plain: Color32,
    pub comment: Color32,
    pub string: Color32,
    pub keyword: Color32,
    pub number: Color32,
    pub function: Color32,
    pub ty: Color32,
    pub constant: Color32,
    pub variable: Color32,
    pub operator: Color32,
    pub punctuation: Color32,
    pub tag: Color32,
    pub attribute: Color32,
    pub heading: Color32,
}

impl SyntaxPalette {
    pub fn light() -> Self {
        Self {
            plain: rgb(0x2E, 0x2A, 0x26),
            comment: rgb(0x8C, 0x85, 0x79),
            string: rgb(0x5C, 0x77, 0x46),
            keyword: rgb(0x27, 0x63, 0x45),
            number: rgb(0x94, 0x64, 0x1C),
            function: rgb(0x3B, 0x68, 0x76),
            ty: rgb(0x74, 0x57, 0x89),
            constant: rgb(0x94, 0x64, 0x1C),
            variable: rgb(0x4A, 0x45, 0x3E),
            operator: rgb(0x6B, 0x64, 0x5A),
            punctuation: rgb(0x8A, 0x83, 0x77),
            tag: rgb(0x27, 0x63, 0x45),
            attribute: rgb(0x94, 0x64, 0x1C),
            heading: rgb(0x2A, 0x27, 0x23),
        }
    }

    pub fn dark() -> Self {
        Self {
            plain: rgb(0xE6, 0xDF, 0xD3),
            comment: rgb(0x80, 0x79, 0x6D),
            string: rgb(0xA8, 0xBD, 0x8A),
            keyword: rgb(0x98, 0xD4, 0xB2),
            number: rgb(0xDA, 0xB4, 0x6C),
            function: rgb(0x8E, 0xBC, 0xC5),
            ty: rgb(0xC5, 0xA8, 0xD6),
            constant: rgb(0xDA, 0xB4, 0x6C),
            variable: rgb(0xCF, 0xC7, 0xBA),
            operator: rgb(0xA7, 0x9F, 0x93),
            punctuation: rgb(0x8A, 0x82, 0x77),
            tag: rgb(0x98, 0xD4, 0xB2),
            attribute: rgb(0xDA, 0xB4, 0x6C),
            heading: rgb(0xEC, 0xE6, 0xDB),
        }
    }

    pub fn for_theme(theme: ResolvedTheme) -> Self {
        match theme {
            ResolvedTheme::Light => Self::light(),
            ResolvedTheme::Dark => Self::dark(),
        }
    }

    /// Derive a syntax palette from a semantic palette, for theme families
    /// without a hand-tuned syntax table.
    pub fn from_palette(p: &Palette) -> Self {
        Self {
            plain: p.text_primary,
            comment: p.text_tertiary,
            string: p.success,
            keyword: p.accent_text,
            number: p.warning,
            function: p.link,
            ty: p.accent_text,
            constant: p.warning,
            variable: p.text_secondary,
            operator: p.text_secondary,
            punctuation: p.text_tertiary,
            tag: p.accent_text,
            attribute: p.warning,
            heading: p.text_primary,
        }
    }

    pub fn color(&self, kind: liltmd_core::highlight::TokenKind) -> Color32 {
        use liltmd_core::highlight::TokenKind as K;
        match kind {
            K::Plain => self.plain,
            K::Comment => self.comment,
            K::String => self.string,
            K::Keyword => self.keyword,
            K::Number => self.number,
            K::Function => self.function,
            K::Type => self.ty,
            K::Constant => self.constant,
            K::Variable => self.variable,
            K::Operator => self.operator,
            K::Punctuation => self.punctuation,
            K::Tag => self.tag,
            K::Attribute => self.attribute,
            K::Heading => self.heading,
        }
    }
}

/// Layout metrics shared by all components. Base values describe the
/// comfortable interface; `Metrics::scaled` applies the user's interface
/// scale (0.8–1.3).
#[derive(Debug, Clone, Copy)]
pub struct Metrics {
    pub radius_sm: u8,
    pub radius_md: u8,
    pub radius_lg: u8,
    pub toolbar_height: f32,
    pub tab_height: f32,
    pub status_height: f32,
    pub panel_padding: f32,
    pub control_height: f32,
    pub icon_size: f32,
    /// Interface scale factor (1.0 = 100%).
    pub scale: f32,
}

impl Metrics {
    pub const fn new() -> Self {
        Self::scaled(1.0)
    }

    pub const fn scaled(scale: f32) -> Self {
        Self {
            radius_sm: 4,
            radius_md: 6,
            radius_lg: 10,
            toolbar_height: 44.0 * scale,
            tab_height: 42.0 * scale,
            status_height: 28.0 * scale,
            panel_padding: 14.0 * scale,
            control_height: 32.0 * scale,
            icon_size: 18.0 * scale,
            scale,
        }
    }
}

/// Bundled document body typefaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DocFont {
    #[default]
    Serif,
    Sans,
    Mono,
    Geist,
}

impl DocFont {
    pub fn label(self) -> &'static str {
        match self {
            DocFont::Serif => "Serif",
            DocFont::Sans => "Sans",
            DocFont::Mono => "Mono",
            DocFont::Geist => "Geist",
        }
    }

    pub fn all() -> [DocFont; 4] {
        [DocFont::Serif, DocFont::Sans, DocFont::Mono, DocFont::Geist]
    }
}

/// Typography and document layout settings controlled by the user.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TypographySettings {
    /// Body font size for documents in logical pixels.
    pub doc_font_size: f32,
    /// Maximum reading width of the document column in logical pixels.
    pub reading_width: f32,
    /// Editor density: 0 = compact, 1 = comfortable, 2 = spacious.
    pub density: u8,
    /// Typeface family used for document body text.
    pub doc_font: DocFont,
    /// Interface scale (font sizes, icons, control heights and toolbar
    /// padding). 1.0 is the designed default.
    pub ui_scale: f32,
    /// Source editor font size.
    pub source_font_size: f32,
    /// Enable word wrap in the source editor.
    pub source_wrap: bool,
    /// Show line numbers in the source editor.
    pub source_line_numbers: bool,
    /// Show hidden Markdown markers in the visual editor.
    pub show_markers: bool,
}

impl Default for TypographySettings {
    fn default() -> Self {
        Self {
            doc_font_size: 16.0,
            reading_width: 760.0,
            density: 1,
            doc_font: DocFont::Serif,
            ui_scale: 1.0,
            source_font_size: 14.5,
            source_wrap: true,
            source_line_numbers: true,
            show_markers: false,
        }
    }
}

impl TypographySettings {
    pub fn density_scale(&self) -> f32 {
        match self.density {
            0 => 0.82,
            2 => 1.22,
            _ => 1.0,
        }
    }

    pub fn doc_line_gap(&self) -> f32 {
        match self.density {
            0 => 4.0,
            2 => 12.0,
            _ => 8.0,
        }
    }

    pub fn body_family(&self) -> FontFamily {
        match self.doc_font {
            DocFont::Serif => fonts::family(fonts::DOC_SERIF),
            DocFont::Sans => fonts::family(fonts::DOC_SANS),
            DocFont::Geist => fonts::family(fonts::DOC_GEIST),
            DocFont::Mono => fonts::family(fonts::MONO_FAMILY),
        }
    }

    pub fn body_medium_family(&self) -> FontFamily {
        match self.doc_font {
            DocFont::Serif => fonts::family(fonts::DOC_SERIF_MEDIUM),
            DocFont::Sans => fonts::family(fonts::DOC_SANS_MEDIUM),
            DocFont::Geist => fonts::family(fonts::DOC_GEIST_MEDIUM),
            DocFont::Mono => fonts::family(fonts::MONO_MEDIUM),
        }
    }

    pub fn body_semibold_family(&self) -> FontFamily {
        match self.doc_font {
            DocFont::Serif => fonts::family(fonts::DOC_SERIF_SEMIBOLD),
            DocFont::Sans => fonts::family(fonts::DOC_SANS_SEMIBOLD),
            DocFont::Geist => fonts::family(fonts::DOC_GEIST_SEMIBOLD),
            DocFont::Mono => fonts::family(fonts::MONO_SEMIBOLD),
        }
    }

    pub fn body_bold_family(&self) -> FontFamily {
        match self.doc_font {
            DocFont::Serif => fonts::family(fonts::DOC_SERIF_BOLD),
            DocFont::Sans => fonts::family(fonts::DOC_SANS_BOLD),
            DocFont::Geist => fonts::family(fonts::DOC_GEIST_BOLD),
            DocFont::Mono => fonts::family(fonts::MONO_BOLD),
        }
    }

    pub fn body_italic_family(&self) -> FontFamily {
        match self.doc_font {
            DocFont::Serif => fonts::family(fonts::DOC_SERIF_ITALIC),
            DocFont::Sans => fonts::family(fonts::DOC_SANS_ITALIC),
            DocFont::Geist => fonts::family(fonts::DOC_GEIST_ITALIC),
            DocFont::Mono => fonts::family(fonts::MONO_ITALIC),
        }
    }

    pub fn body_bold_italic_family(&self) -> FontFamily {
        match self.doc_font {
            DocFont::Serif => fonts::family(fonts::DOC_SERIF_BOLD_ITALIC),
            DocFont::Sans => fonts::family(fonts::DOC_SANS_BOLD_ITALIC),
            // Neither family has a bold italic face in the bundle.
            DocFont::Mono | DocFont::Geist => self.body_bold_family(),
        }
    }

    /// Font size for a heading level (1..=6) relative to the body size.
    pub fn heading_size(&self, level: u8) -> f32 {
        let base = self.doc_font_size;
        match level {
            1 => base * 1.95,
            2 => base * 1.55,
            3 => base * 1.28,
            4 => base * 1.12,
            5 => base * 1.0,
            _ => base * 0.92,
        }
    }
}

/// Complete resolved theme handed to the UI each frame.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub resolved: ResolvedTheme,
    pub palette: Palette,
    pub syntax: SyntaxPalette,
    pub metrics: Metrics,
    /// Chrome density multiplier (0.88 compact, 1.0 regular, 1.14 roomy).
    /// Applied to toolbar heights and control padding on top of the
    /// interface scale; text sizes follow the interface scale only.
    pub chrome_scale: f32,
}

impl Theme {
    pub fn new(resolved: ResolvedTheme) -> Self {
        Self::with_scale(resolved, 1.0)
    }

    pub fn with_scale(resolved: ResolvedTheme, scale: f32) -> Self {
        Self {
            resolved,
            palette: Palette::for_theme(resolved),
            syntax: SyntaxPalette::for_theme(resolved),
            metrics: Metrics::scaled(scale),
            chrome_scale: 1.0,
        }
    }

    /// Chrome density factor for the stored `toolbar_density` (0/1/2).
    pub fn density_factor(density: u8) -> f32 {
        match density {
            0 => 0.88,
            2 => 1.14,
            _ => 1.0,
        }
    }

    /// Build a theme for a named family (built-in or custom spec).
    pub fn for_family(
        resolved: ResolvedTheme,
        family: &str,
        custom: &[crate::themes::ThemeSpec],
        scale: f32,
    ) -> Self {
        let mut theme = crate::themes::build_family_theme(resolved, family, custom);
        theme.metrics = Metrics::scaled(scale);
        theme
    }

    /// Interface unit relative to the designed baseline (for controls that
    /// need a derived sub-size). Includes the chrome density multiplier.
    pub fn unit(&self) -> f32 {
        self.metrics.scale * self.chrome_scale
    }

    pub fn toolbar_height(&self) -> f32 {
        self.metrics.toolbar_height * self.chrome_scale
    }

    pub fn menu_height(&self) -> f32 {
        self.control_height() + 4.0 * self.unit()
    }

    pub fn tab_height(&self) -> f32 {
        self.metrics.tab_height * self.chrome_scale
    }

    pub fn status_height(&self) -> f32 {
        self.metrics.status_height * self.chrome_scale
    }

    pub fn control_height(&self) -> f32 {
        self.metrics.control_height * self.chrome_scale
    }

    pub fn is_dark(&self) -> bool {
        self.resolved.is_dark()
    }

    pub fn radius(&self, r: u8) -> CornerRadius {
        CornerRadius::same(r)
    }

    /// Apply global egui style for chrome/UI widgets.
    pub fn apply_global(&self, ctx: &Context, typography: &TypographySettings) {
        fonts::set_ui_scale(typography.ui_scale);
        let p = &self.palette;
        let mut visuals = if self.is_dark() {
            Visuals::dark()
        } else {
            Visuals::light()
        };
        visuals.dark_mode = self.is_dark();
        visuals.override_text_color = Some(p.text_primary);
        visuals.panel_fill = p.bg_panel;
        visuals.window_fill = p.bg_elevated;
        visuals.window_stroke = Stroke::new(1.0, p.border_subtle);
        visuals.window_corner_radius = self.radius(self.metrics.radius_lg);
        visuals.menu_corner_radius = self.radius(self.metrics.radius_md);
        visuals.window_shadow = egui::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: p.shadow,
        };
        visuals.popup_shadow = egui::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: p.shadow,
        };
        visuals.hyperlink_color = p.link;
        visuals.faint_bg_color = p.bg_subtle;
        visuals.extreme_bg_color = p.code_bg;
        visuals.error_fg_color = p.danger;
        visuals.warn_fg_color = p.warning;
        self.apply_text_visuals(&mut visuals);
        visuals.widgets.noninteractive.bg_fill = p.bg_panel;
        visuals.widgets.noninteractive.weak_bg_fill = p.bg_panel;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border_subtle);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
        visuals.widgets.noninteractive.corner_radius = self.radius(self.metrics.radius_md);

        visuals.widgets.inactive.bg_fill = p.scrollbar;
        visuals.widgets.inactive.weak_bg_fill = p.bg_panel;
        visuals.widgets.inactive.bg_stroke = Stroke::new(0.0, Color32::TRANSPARENT);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_secondary);
        visuals.widgets.inactive.corner_radius = self.radius(self.metrics.radius_sm);

        visuals.widgets.hovered.bg_fill = p.scrollbar_hover;
        visuals.widgets.hovered.weak_bg_fill = p.bg_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(0.0, Color32::TRANSPARENT);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
        visuals.widgets.hovered.corner_radius = self.radius(self.metrics.radius_sm);

        visuals.widgets.active.bg_fill = p.accent;
        visuals.widgets.active.weak_bg_fill = p.bg_active;
        visuals.widgets.active.bg_stroke = Stroke::new(0.0, Color32::TRANSPARENT);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text_primary);
        visuals.widgets.active.corner_radius = self.radius(self.metrics.radius_sm);

        visuals.widgets.open.bg_fill = p.bg_hover;
        visuals.widgets.open.weak_bg_fill = p.bg_hover;
        visuals.widgets.open.bg_stroke = Stroke::new(0.0, Color32::TRANSPARENT);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, p.text_primary);
        visuals.widgets.open.corner_radius = self.radius(self.metrics.radius_sm);

        ctx.set_theme(if self.is_dark() {
            egui::ThemePreference::Dark
        } else {
            egui::ThemePreference::Light
        });
        ctx.set_visuals_of(egui::Theme::Light, visuals.clone());
        ctx.set_visuals_of(egui::Theme::Dark, visuals);
        ctx.all_styles_mut(|style| {
            let u = self.metrics.scale * typography.density_scale();
            style.text_styles.insert(
                TextStyle::Small,
                FontId::new(11.5 * self.metrics.scale, fonts::ui()),
            );
            style.text_styles.insert(
                TextStyle::Body,
                FontId::new(13.5 * self.metrics.scale, fonts::ui()),
            );
            style.text_styles.insert(
                TextStyle::Button,
                FontId::new(13.0 * self.metrics.scale, fonts::ui_medium()),
            );
            style.text_styles.insert(
                TextStyle::Monospace,
                FontId::new(typography.source_font_size - 1.5, fonts::mono()),
            );
            style.text_styles.insert(
                TextStyle::Heading,
                FontId::new(19.0 * self.metrics.scale, fonts::ui_semibold()),
            );
            style.spacing.item_spacing = egui::vec2(8.0 * u, 6.0 * u);
            style.spacing.button_padding = egui::vec2(10.0 * u, 5.0 * u);
            style.spacing.menu_margin = egui::Margin::same((6.0 * u) as i8);
            style.spacing.window_margin = egui::Margin::same((12.0 * u) as i8);
            style.spacing.indent = 18.0 * u;
            style.spacing.interact_size = egui::vec2(32.0 * u, 28.0 * u);
            style.spacing.scroll.bar_width = 9.0;
            style.spacing.scroll.floating = false;
            style.spacing.scroll.foreground_color = false;
            style.spacing.scroll.content_margin = egui::Margin::same(0);
            style.animation_time = 0.12;
            style.interaction.tooltip_delay = 0.45;
            style.interaction.show_tooltips_only_when_still = true;
            style.interaction.selectable_labels = false;
        });
    }

    fn apply_text_visuals(&self, v: &mut Visuals) {
        let p = &self.palette;
        v.selection.bg_fill = p.selection;
        // egui uses this stroke to recolour selected glyphs, not the caret.
        v.selection.stroke = Stroke::new(1.0, p.selection_text);
        v.text_cursor.stroke = Stroke::new(1.5, p.caret);
    }

    /// Colours used by egui's text cursor and selection inside editors.
    pub fn editor_visuals(&self) -> Visuals {
        let mut v = Visuals::dark();
        let p = &self.palette;
        v.dark_mode = self.is_dark();
        v.override_text_color = Some(p.text_primary);
        self.apply_text_visuals(&mut v);
        v.extreme_bg_color = p.bg_editor;
        v.panel_fill = p.bg_editor;
        v.widgets.noninteractive.bg_stroke = Stroke::new(0.0, Color32::TRANSPARENT);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast_ratio(a: Color32, b: Color32) -> f32 {
        fn lum(c: Color32) -> f32 {
            fn channel(v: u8) -> f32 {
                let s = v as f32 / 255.0;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            }
            0.2126 * channel(c.r()) + 0.7152 * channel(c.g()) + 0.0722 * channel(c.b())
        }
        let (a, b) = (lum(a) + 0.05, lum(b) + 0.05);
        a.max(b) / a.min(b)
    }

    #[test]
    fn default_editor_accents_stand_out_on_paper_and_panels() {
        for p in [Palette::light(), Palette::dark()] {
            for (fg, bg, minimum) in [
                (p.link, p.bg_editor, 4.5),
                (p.accent_text, p.bg_selected, 4.5),
                (p.caret, p.bg_editor, 3.0),
                (p.accent, p.bg_editor, 3.0),
                (p.accent, p.bg_panel, 3.0),
            ] {
                let ratio = contrast_ratio(fg, bg);
                assert!(ratio >= minimum, "{fg:?} on {bg:?}: {ratio:.2}:1");
            }
        }
    }

    #[test]
    fn dark_input_border_meets_three_to_one_contrast() {
        let p = Palette::dark();
        for surface in [p.bg_elevated, p.bg_editor] {
            let ratio = contrast_ratio(p.input_border, surface);
            assert!(
                ratio >= 3.0,
                "dark input border {ratio:.2}:1 against {surface:?}"
            );
        }
    }
}
