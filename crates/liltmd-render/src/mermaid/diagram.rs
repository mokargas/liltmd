use std::sync::Arc;

use egui::{vec2, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2};

use super::layout::{layout_flowchart, layout_sequence, FlowLayout, SeqLayout};
use super::paint::{paint_flow, paint_sequence};
use super::parser::{parse_flowchart, parse_sequence};
use super::MermaidStyle;
use crate::cache::{font_probe, with_cache, FontProbe, LruCache};

pub(super) const MAX_HEIGHT: f32 = 2000.0;
const MAX_CARD_RAW_H: f32 = 220.0;
const MERMAID_CACHE_ID: &str = "liltmd-render::mermaid-layouts";
pub(super) const MERMAID_CACHE_CAP: usize = 32;
const MERMAID_MAX_SRC_BYTES: usize = 32 * 1024;

/// Uniform-fit math: returns the scale factor and the allocated size (height
/// capped at `MAX_HEIGHT`). Never divides by zero or produces NaN.
pub(super) fn compute_fit(layout_w: f32, layout_h: f32, avail_w: f32) -> (f32, Vec2) {
    let lw = if layout_w.is_finite() && layout_w > 0.0 {
        layout_w
    } else {
        1.0
    };
    let lh = if layout_h.is_finite() && layout_h > 0.0 {
        layout_h
    } else {
        1.0
    };
    let mut scale = 1.0f32;
    if avail_w.is_finite() && avail_w > 0.0 && lw > avail_w {
        scale = avail_w / lw;
    }
    if !scale.is_finite() || scale <= 0.0 {
        scale = 1.0;
    }
    let w = (lw * scale).max(1.0);
    let h = (lh * scale).clamp(1.0, MAX_HEIGHT);
    (scale, vec2(w, h))
}

// ---------------------------------------------------------------------------
// Diagram classification
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub(super) enum DiagramKind {
    Empty,
    Flowchart,
    Sequence,
    Unsupported(String),
}

pub(super) fn classify(src: &str) -> DiagramKind {
    let first = src
        .lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}'))
        .find(|l| !l.is_empty() && !l.starts_with("%%"));
    let first = match first {
        Some(l) => l,
        None => return DiagramKind::Empty,
    };
    let lower = first.to_ascii_lowercase();
    let kw: String = lower
        .chars()
        .take_while(|c| !c.is_whitespace() && *c != ';')
        .collect();
    match kw.as_str() {
        "flowchart" | "graph" => DiagramKind::Flowchart,
        "sequencediagram" => DiagramKind::Sequence,
        _ => DiagramKind::Unsupported(diagram_type_name(&kw)),
    }
}

fn diagram_type_name(kw: &str) -> String {
    match kw.to_ascii_lowercase().as_str() {
        "classdiagram" => "classDiagram".into(),
        "statediagram" | "statediagram-v2" => "stateDiagram".into(),
        "erdiagram" => "erDiagram".into(),
        "gitgraph" => "gitGraph".into(),
        "quadrantchart" => "quadrantChart".into(),
        "xychart-beta" => "xychart-beta".into(),
        "requirementdiagram" => "requirementDiagram".into(),
        "sankey-beta" => "sankey-beta".into(),
        "block-beta" => "block-beta".into(),
        "packet-beta" => "packet-beta".into(),
        "architecture-beta" => "architecture-beta".into(),
        "radar-beta" => "radar-beta".into(),
        "treemap-beta" => "treemap-beta".into(),
        "c4context" | "c4container" | "c4component" | "c4dynamic" | "c4deployment" => {
            "C4Context".into()
        }
        "gantt" => "gantt".into(),
        "pie" => "pie".into(),
        "journey" => "journey".into(),
        "mindmap" => "mindmap".into(),
        "timeline" => "timeline".into(),
        "kanban" => "kanban".into(),
        "zenuml" => "zenuml".into(),
        "info" => "info".into(),
        _ => {
            if kw.is_empty() {
                "unknown".into()
            } else {
                kw.to_string()
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Public entry point and cards
// ---------------------------------------------------------------------------

fn sanitize_font_px(px: f32) -> f32 {
    if px.is_finite() {
        px.clamp(6.0, 96.0)
    } else {
        14.0
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct DiagramKey {
    src: String,
    font_px_bits: u32,
}

#[derive(Clone)]
enum CachedFlow {
    Layout(Arc<FlowLayout>),
    ParseError,
}

#[derive(Clone)]
enum CachedSequence {
    Layout(Arc<SeqLayout>),
    ParseError,
}

#[derive(Clone)]
struct MermaidCache {
    fonts: Option<FontProbe>,
    flow: LruCache<DiagramKey, CachedFlow>,
    sequence: LruCache<DiagramKey, CachedSequence>,
    #[cfg(test)]
    hits: usize,
    #[cfg(test)]
    misses: usize,
}

impl Default for MermaidCache {
    fn default() -> Self {
        Self {
            fonts: None,
            flow: LruCache::new(MERMAID_CACHE_CAP),
            sequence: LruCache::new(MERMAID_CACHE_CAP),
            #[cfg(test)]
            hits: 0,
            #[cfg(test)]
            misses: 0,
        }
    }
}

impl MermaidCache {
    fn refresh_fonts(&mut self, probe: &FontProbe) {
        if self.fonts.as_ref() != Some(probe) {
            self.flow.clear();
            self.sequence.clear();
            self.fonts = Some(probe.clone());
        }
    }
}

fn cached_flow(ui: &Ui, src: &str, font_px: f32, style: &MermaidStyle) -> CachedFlow {
    let key = DiagramKey {
        src: src.to_string(),
        font_px_bits: font_px.to_bits(),
    };
    let probe = font_probe(ui.ctx());
    let cached = with_cache::<MermaidCache, _>(ui.ctx(), MERMAID_CACHE_ID, |cache| {
        cache.refresh_fonts(&probe);
        let hit = cache.flow.get(&key).cloned();
        #[cfg(test)]
        if hit.is_some() {
            cache.hits += 1;
        } else {
            cache.misses += 1;
        }
        hit
    });
    if let Some(cached) = cached {
        return cached;
    }

    let outcome = match parse_flowchart(src) {
        Ok(fc) => {
            let painter = ui.painter();
            let measure = |t: &str, px: f32| -> Vec2 {
                painter
                    .layout_no_wrap(t.to_string(), FontId::proportional(px), style.text)
                    .size()
            };
            CachedFlow::Layout(Arc::new(layout_flowchart(&fc, font_px, &measure)))
        }
        Err(_) => CachedFlow::ParseError,
    };
    let insert_probe = font_probe(ui.ctx());
    with_cache::<MermaidCache, _>(ui.ctx(), MERMAID_CACHE_ID, |cache| {
        cache.refresh_fonts(&insert_probe);
        if key.src.len() <= MERMAID_MAX_SRC_BYTES {
            cache.flow.insert(key, outcome.clone());
        }
    });
    outcome
}

fn cached_sequence(ui: &Ui, src: &str, font_px: f32, style: &MermaidStyle) -> CachedSequence {
    let key = DiagramKey {
        src: src.to_string(),
        font_px_bits: font_px.to_bits(),
    };
    let probe = font_probe(ui.ctx());
    let cached = with_cache::<MermaidCache, _>(ui.ctx(), MERMAID_CACHE_ID, |cache| {
        cache.refresh_fonts(&probe);
        let hit = cache.sequence.get(&key).cloned();
        #[cfg(test)]
        if hit.is_some() {
            cache.hits += 1;
        } else {
            cache.misses += 1;
        }
        hit
    });
    if let Some(cached) = cached {
        return cached;
    }

    let outcome = match parse_sequence(src) {
        Ok(seq) => {
            let painter = ui.painter();
            let measure = |t: &str, px: f32| -> Vec2 {
                painter
                    .layout_no_wrap(t.to_string(), FontId::proportional(px), style.text)
                    .size()
            };
            CachedSequence::Layout(Arc::new(layout_sequence(&seq, font_px, &measure)))
        }
        Err(_) => CachedSequence::ParseError,
    };
    let insert_probe = font_probe(ui.ctx());
    with_cache::<MermaidCache, _>(ui.ctx(), MERMAID_CACHE_ID, |cache| {
        cache.refresh_fonts(&insert_probe);
        if key.src.len() <= MERMAID_MAX_SRC_BYTES {
            cache.sequence.insert(key, outcome.clone());
        }
    });
    outcome
}

fn show_flow_source(ui: &mut Ui, src: &str, style: &MermaidStyle) -> Response {
    let font_px = sanitize_font_px(style.font_px);
    match cached_flow(ui, src, font_px, style) {
        CachedFlow::Layout(layout) => show_flow_layout(ui, &layout, font_px, style),
        CachedFlow::ParseError => show_card(
            ui,
            "Mermaid · flowchart · parse error",
            Some(src),
            false,
            true,
            style,
        ),
    }
}

fn show_sequence_source(ui: &mut Ui, src: &str, style: &MermaidStyle) -> Response {
    let font_px = sanitize_font_px(style.font_px);
    match cached_sequence(ui, src, font_px, style) {
        CachedSequence::Layout(layout) => show_sequence_layout(ui, &layout, font_px, style),
        CachedSequence::ParseError => show_card(
            ui,
            "Mermaid · sequenceDiagram · parse error",
            Some(src),
            false,
            true,
            style,
        ),
    }
}

fn show_flow_layout(
    ui: &mut Ui,
    layout: &FlowLayout,
    font_px: f32,
    style: &MermaidStyle,
) -> Response {
    let (k, size) = compute_fit(layout.width, layout.height, ui.available_width());
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut s = *style;
    s.font_px = font_px;
    paint_flow(&painter, rect.min, k, layout, &s);
    response
}

fn show_sequence_layout(
    ui: &mut Ui,
    layout: &SeqLayout,
    font_px: f32,
    style: &MermaidStyle,
) -> Response {
    let (k, size) = compute_fit(layout.width, layout.height, ui.available_width());
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut s = *style;
    s.font_px = font_px;
    paint_sequence(&painter, rect.min, k, layout, &s);
    response
}

#[cfg(test)]
#[derive(Debug)]
pub(super) struct MermaidCacheStats {
    pub hits: usize,
    pub misses: usize,
    pub flow_len: usize,
    pub sequence_len: usize,
}

#[cfg(test)]
pub(super) fn cache_stats(ctx: &egui::Context) -> MermaidCacheStats {
    with_cache::<MermaidCache, _>(ctx, MERMAID_CACHE_ID, |cache| MermaidCacheStats {
        hits: cache.hits,
        misses: cache.misses,
        flow_len: cache.flow.len(),
        sequence_len: cache.sequence.len(),
    })
}

/// Fallback card: header line plus either raw monospace source or an
/// "Empty diagram" message.
fn show_card(
    ui: &mut Ui,
    header: &str,
    raw: Option<&str>,
    empty: bool,
    is_error: bool,
    style: &MermaidStyle,
) -> Response {
    let pad = 12.0f32;
    let font_px = sanitize_font_px(style.font_px);
    let header_px = (font_px - 1.0).max(8.0);
    let header_color = if is_error { style.error } else { style.muted };
    let avail = ui.available_width();
    let outer_w = if avail.is_finite() && avail > 48.0 {
        avail.min(760.0)
    } else {
        420.0
    };
    let inner_w = (outer_w - 2.0 * pad).max(40.0);

    let (header_galley, body_galley, width, height, body_is_raw) = {
        let p = ui.painter();
        let hg = p.layout_no_wrap(
            header.to_string(),
            FontId::proportional(header_px),
            header_color,
        );
        if empty {
            let bg = p.layout_no_wrap(
                "Empty diagram".to_string(),
                FontId::proportional(font_px),
                style.muted,
            );
            let w = (hg.size().x.max(bg.size().x) + 2.0 * pad)
                .min(outer_w)
                .max(120.0);
            let h = (pad * 2.0 + hg.size().y + 4.0 + bg.size().y).min(MAX_HEIGHT);
            (hg, bg, w, h, false)
        } else {
            let raw_text = raw.unwrap_or("").trim_end().to_string();
            let bg = p.layout(raw_text, FontId::monospace(header_px), style.text, inner_w);
            let content_h = bg.size().y.min(MAX_CARD_RAW_H);
            let h = (pad * 2.0 + hg.size().y + 8.0 + content_h).min(MAX_HEIGHT);
            (hg, bg, outer_w, h, true)
        }
    };

    let (rect, response) =
        ui.allocate_exact_size(vec2(width.max(1.0), height.max(1.0)), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, CornerRadius::same(6), style.node_fill);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, style.node_stroke),
        StrokeKind::Inside,
    );
    let mut cursor = rect.min + vec2(pad, pad);
    let hsize = header_galley.size();
    painter.galley(cursor, header_galley, header_color);
    cursor.y += hsize.y + if body_is_raw { 8.0 } else { 4.0 };
    let content_h = body_galley.size().y.min(if body_is_raw {
        MAX_CARD_RAW_H
    } else {
        MAX_HEIGHT
    });
    let clip = Rect::from_min_size(cursor, vec2((rect.width() - 2.0 * pad).max(1.0), content_h))
        .intersect(rect);
    painter.with_clip_rect(clip).galley(
        cursor,
        body_galley,
        if body_is_raw { style.text } else { style.muted },
    );
    response
}

/// Render a Mermaid diagram from `src` into `ui`.
pub fn show_mermaid(ui: &mut Ui, src: &str, style: &MermaidStyle) -> Response {
    match classify(src) {
        DiagramKind::Empty => show_card(ui, "Mermaid", None, true, false, style),
        DiagramKind::Unsupported(t) => show_card(
            ui,
            &format!("Mermaid · {}", t),
            Some(src),
            false,
            false,
            style,
        ),
        DiagramKind::Flowchart => show_flow_source(ui, src, style),
        DiagramKind::Sequence => show_sequence_source(ui, src, style),
    }
}
