//! Native Mermaid diagram renderer for egui: flowcharts, sequence diagrams, and
//! a raw-source card for unsupported diagram types. Parsing, layout, and
//! painting are self-contained; layout is pure and unit-testable.

mod diagram;
mod layout;
mod paint;
mod parser;

#[cfg(test)]
mod tests;

pub use diagram::show_mermaid;

use egui::Color32;

/// Visual parameters for Mermaid diagrams.
#[derive(Debug, Clone, Copy)]
pub struct MermaidStyle {
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub node_fill: Color32,
    pub node_stroke: Color32,
    pub accent: Color32,
    pub error: Color32,
    pub font_px: f32,
}

impl Default for MermaidStyle {
    fn default() -> Self {
        Self {
            text: Color32::from_gray(230),
            muted: Color32::from_gray(150),
            line: Color32::from_gray(150),
            node_fill: Color32::from_gray(40),
            node_stroke: Color32::from_gray(110),
            accent: Color32::from_rgb(200, 120, 80),
            error: Color32::from_rgb(220, 100, 100),
            font_px: 14.0,
        }
    }
}
