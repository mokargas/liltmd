//! Workspace docking: the five dockable panes, built-in layout presets and
//! the dock styling derived from the LiltMD design tokens.

use eframe::egui::{self, Margin, Stroke};
use egui_dock::{DockState, NodeIndex, Style as DockStyle, TabInteractionStyle};

use crate::theme::Theme;

/// A dockable pane. Each pane shows content for the active document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Pane {
    Source,
    Visual,
    Preview,
    Outline,
    Find,
}

impl Pane {
    pub fn title(self) -> &'static str {
        match self {
            Pane::Source => "Source editor",
            Pane::Visual => "Visual editor",
            Pane::Preview => "Preview · Read-only",
            Pane::Outline => "Outline",
            Pane::Find => "Find & Replace",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Pane::Source => "pane-source",
            Pane::Visual => "pane-visual",
            Pane::Preview => "pane-preview",
            Pane::Outline => "pane-outline",
            Pane::Find => "pane-find",
        }
    }

    pub fn all() -> [Pane; 5] {
        [
            Pane::Source,
            Pane::Visual,
            Pane::Preview,
            Pane::Outline,
            Pane::Find,
        ]
    }

    pub fn is_document_view(self) -> bool {
        matches!(self, Pane::Source | Pane::Visual | Pane::Preview)
    }
}

/// Chrome settings attached to a built-in preset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetChrome {
    pub sidebar_visible: bool,
    pub toolbar_visible: bool,
    pub status_bar_visible: bool,
}

/// Built-in workspace presets.
pub const PRESETS: &[(&str, &str)] = &[
    ("Default", "Visual editor with the outline at hand"),
    ("Source", "Markdown source with syntax highlighting"),
    ("Split", "Source and rendered preview side by side"),
    ("WYSIWYG", "Visual editor beside the rendered preview"),
    ("Writing", "Focused visual editor, outline only"),
    ("Reading", "Clean, read-only preview"),
];

pub fn canonical_preset(name: &str) -> String {
    for (n, _) in PRESETS {
        if n.eq_ignore_ascii_case(name.trim()) {
            return n.to_string();
        }
    }
    name.to_string()
}

pub fn build_preset(name: &str) -> (DockState<Pane>, PresetChrome) {
    let name = canonical_preset(name);
    let name = name.as_str();
    let chrome = match name {
        "Reading" => PresetChrome {
            sidebar_visible: false,
            toolbar_visible: true,
            status_bar_visible: true,
        },
        "Split" | "WYSIWYG" => PresetChrome {
            sidebar_visible: true,
            toolbar_visible: true,
            status_bar_visible: true,
        },
        _ => PresetChrome {
            sidebar_visible: true,
            toolbar_visible: true,
            status_bar_visible: true,
        },
    };
    let dock = match name {
        "Source" => DockState::new(vec![Pane::Source]),
        "Split" => {
            let mut dock = DockState::new(vec![Pane::Source]);
            dock.main_surface_mut()
                .split_right(NodeIndex::root(), 0.5, vec![Pane::Preview]);
            open_pane(&mut dock, Pane::Source);
            dock
        }
        "WYSIWYG" => {
            let mut dock = DockState::new(vec![Pane::Visual]);
            dock.main_surface_mut()
                .split_right(NodeIndex::root(), 0.56, vec![Pane::Preview]);
            open_pane(&mut dock, Pane::Visual);
            dock
        }
        "Writing" => DockState::new(vec![Pane::Visual]),
        "Reading" => DockState::new(vec![Pane::Preview]),
        _ => DockState::new(vec![Pane::Visual]),
    };
    (dock, chrome)
}

pub fn tab_style(theme: &Theme, selected: bool, hovered: bool) -> TabInteractionStyle {
    let p = &theme.palette;
    let (bg_fill, text_color) = if selected {
        (p.accent_soft, p.accent_text)
    } else if hovered {
        (p.bg_hover, p.text_primary)
    } else {
        (egui::Color32::TRANSPARENT, p.text_secondary)
    };
    let mut corner_radius = theme.radius(theme.metrics.radius_md);
    corner_radius.sw = 0;
    corner_radius.se = 0;
    TabInteractionStyle {
        outline_color: egui::Color32::TRANSPARENT,
        corner_radius,
        bg_fill,
        text_color,
    }
}

pub fn tab_font(selected: bool) -> egui::FontId {
    use crate::fonts;
    let family = if selected {
        fonts::ui_semibold()
    } else {
        fonts::ui_medium()
    };
    egui::FontId::new(fonts::fs(12.5), family)
}

pub fn tab_indicator(painter: &egui::Painter, theme: &Theme, rect: egui::Rect) {
    painter.rect_filled(
        rect.with_min_y(rect.bottom() - 2.0),
        0.0,
        theme.palette.accent,
    );
}

/// Build the egui_dock style from the LiltMD theme.
pub fn dock_style(theme: &Theme) -> DockStyle {
    let p = &theme.palette;
    let mut style = DockStyle::from_egui(&egui::Style::default());
    style.dock_area_padding = Some(Margin::same(0));
    style.main_surface_border_stroke = Stroke::NONE;
    style.main_surface_border_rounding = egui::CornerRadius::ZERO;

    style.tab_bar.bg_fill = p.bg_editor;
    style.tab_bar.height = theme.tab_height();
    // File tab controls are centred in the strip above its 1-point separator.
    let top = (theme.tab_height() - 1.0 - theme.control_height()) / 2.0;
    style.tab_bar.inner_margin = Margin {
        top: top.round() as i8,
        ..Margin::symmetric(6, 0)
    };
    style.tab_bar.hline_color = p.border_subtle;
    style.tab_bar.fill_tab_bar = false;
    style.tab_bar.corner_radius = egui::CornerRadius::ZERO;
    style.tab_bar.show_scroll_bar_on_overflow = false;

    style.tab.inactive = tab_style(theme, false, false);
    style.tab.active = style.tab.inactive.clone();
    style.tab.hovered = tab_style(theme, false, true);
    style.tab.focused = tab_style(theme, true, false);
    style.tab.inactive_with_kb_focus = style.tab.hovered.clone();
    style.tab.active_with_kb_focus = style.tab.hovered.clone();
    style.tab.focused_with_kb_focus = style.tab.focused.clone();
    style.tab.hline_below_active_tab_name = true;
    style.tab.spacing = 2.0;
    style.tab.minimum_width = None;
    style.tab.tab_body.inner_margin = Margin::same(0);
    style.tab.tab_body.stroke = Stroke::NONE;
    style.tab.tab_body.corner_radius = egui::CornerRadius::ZERO;
    style.tab.tab_body.bg_fill = p.bg_editor;

    style.separator.width = 1.0;
    style.separator.color_idle = p.border_subtle;
    style.separator.color_hovered = p.accent;
    style.separator.color_dragged = p.accent;
    style.separator.extra = 2.0;

    style.buttons.close_tab_color = p.text_tertiary;
    style.buttons.close_tab_active_color = p.text_primary;
    style.buttons.close_tab_bg_fill = p.bg_hover;
    style.buttons.add_tab_color = p.text_tertiary;
    style.buttons.add_tab_active_color = p.text_primary;
    style.buttons.add_tab_bg_fill = p.bg_hover;
    style.buttons.add_tab_border_color = egui::Color32::TRANSPARENT;
    style.buttons.show_tab_bar_color = p.text_tertiary;
    style.buttons.show_tab_bar_active_color = p.text_primary;
    style.buttons.collapse_tabs_color = p.text_tertiary;
    style.buttons.collapse_tabs_active_color = p.text_primary;
    style.buttons.close_all_tabs_color = p.text_tertiary;
    style.buttons.close_all_tabs_active_color = p.text_primary;
    style.buttons.minimize_window_color = p.text_tertiary;
    style.buttons.minimize_window_active_color = p.text_primary;
    style.buttons.minimize_window_bg_fill = p.bg_hover;
    style.buttons.minimize_window_border_color = egui::Color32::TRANSPARENT;
    style.buttons.collapse_tabs_bg_fill = p.bg_hover;
    style.buttons.close_all_tabs_bg_fill = p.bg_hover;
    style.buttons.add_tab_bg_fill = p.bg_hover;

    style.overlay.selection_color = crate::widgets::with_alpha(p.accent, 0x55);
    style.overlay.selection_stroke_width = 1.5;
    style.overlay.button_color = p.accent_soft;
    style.overlay.button_border_stroke = Stroke::new(1.0, p.accent);
    style.overlay.hovered_leaf_highlight.color = crate::widgets::with_alpha(p.accent, 0x18);
    style.overlay.hovered_leaf_highlight.corner_radius = theme.radius(theme.metrics.radius_md);
    style
}

/// Find the path of a pane if it is docked anywhere.
pub fn find_pane(dock: &DockState<Pane>, pane: Pane) -> Option<egui_dock::TabPath> {
    dock.find_tab(&pane)
}

pub fn has_pane(dock: &DockState<Pane>, pane: Pane) -> bool {
    find_pane(dock, pane).is_some()
}

/// Add a pane to the focused leaf (or main surface when empty).
pub fn open_pane(dock: &mut DockState<Pane>, pane: Pane) {
    if !has_pane(dock, pane) {
        if dock.main_surface().num_tabs() == 0 && dock.surfaces_count() <= 1 {
            *dock = DockState::new(vec![pane]);
        } else {
            dock.push_to_focused_leaf(pane);
        }
    }
    if let Some(path) = find_pane(dock, pane) {
        let _ = dock.set_active_tab(path);
        dock.set_focused_node_and_surface(path.node_path());
    }
}

/// Close a pane if present.
pub fn close_pane(dock: &mut DockState<Pane>, pane: Pane) {
    if let Some(path) = find_pane(dock, pane) {
        dock.remove_tab(path);
    }
}

/// Find and Outline operate on the last document pane, not necessarily the first split.
pub fn document_view(dock: &DockState<Pane>, previous: Option<Pane>) -> Option<Pane> {
    let focused = dock.focused_leaf();
    dock.iter_all_tabs()
        .filter(|(_, pane)| pane.is_document_view())
        .max_by_key(|(path, pane)| {
            let node = path.node_path();
            let visible = dock.leaf(node).is_ok_and(|leaf| leaf.active == path.tab);
            (
                visible && Some(node) == focused,
                Some(**pane) == previous,
                visible,
            )
        })
        .map(|(_, pane)| *pane)
}
