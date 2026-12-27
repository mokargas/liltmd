#![allow(deprecated)]

//! Native egui renderers for rich content that Markdown cannot express alone:
//! LaTeX math and Mermaid diagrams. Independent of the rest of the app so the
//! renderers can be unit-tested and reused.

mod cache;
pub mod math;
pub mod mermaid;
