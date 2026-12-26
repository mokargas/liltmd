//! Native Mermaid diagram renderer for egui: flowcharts, sequence diagrams, and
//! a raw-source card for unsupported diagram types. Parsing, layout, and
//! painting are self-contained; layout is pure and unit-testable.

use std::cmp::Ordering;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2,
};

const PAD: f32 = 12.0;
const RANK_GAP: f32 = 56.0;
const NODE_GAP: f32 = 28.0;
const NODE_PAD_X: f32 = 14.0;
const NODE_PAD_Y: f32 = 8.0;
const MIN_NODE_W: f32 = 56.0;
const MAX_HEIGHT: f32 = 2000.0;
const MAX_CARD_RAW_H: f32 = 220.0;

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

type Measure<'a> = &'a dyn Fn(&str, f32) -> Vec2;

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

fn norm(v: Vec2) -> Vec2 {
    let l = v.length();
    if l > 1e-6 && l.is_finite() {
        v / l
    } else {
        vec2(1.0, 0.0)
    }
}

fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let x = u * u * u * p0.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * p3.x;
    let y = u * u * u * p0.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * p3.y;
    pos2(x, y)
}

/// Uniform-fit math: returns the scale factor and the allocated size (height
/// capped at `MAX_HEIGHT`). Never divides by zero or produces NaN.
fn compute_fit(layout_w: f32, layout_h: f32, avail_w: f32) -> (f32, Vec2) {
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
enum DiagramKind {
    Empty,
    Flowchart,
    Sequence,
    Unsupported(String),
}

fn classify(src: &str) -> DiagramKind {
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
// Flowchart model and parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RankDir {
    TD,
    LR,
    RL,
    BT,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeShape {
    Rect,
    Round,
    Stadium,
    Subroutine,
    Cylinder,
    Circle,
    Diamond,
    Hexagon,
    Asymmetric,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EdgeStyle {
    Solid,
    Dotted,
    Thick,
    Invisible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EdgeHead {
    None,
    Arrow,
    Circle,
    Cross,
}

#[derive(Debug, Clone)]
struct FlowNode {
    id: String,
    label: String,
    shape: NodeShape,
}

#[derive(Debug, Clone)]
struct FlowEdge {
    from: usize,
    to: usize,
    label: Option<String>,
    style: EdgeStyle,
    head: EdgeHead,
}

#[derive(Debug, Clone)]
struct Subgraph {
    title: String,
    members: Vec<usize>,
}

#[derive(Debug, Clone)]
struct Flowchart {
    nodes: Vec<FlowNode>,
    edges: Vec<FlowEdge>,
    subgraphs: Vec<Subgraph>,
    dir: RankDir,
}

fn skip_ws(c: &[char], pos: &mut usize) {
    while *pos < c.len() && c[*pos].is_whitespace() {
        *pos += 1;
    }
}

fn split_statements(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    for ch in line.chars() {
        if ch == '"' {
            in_quote = !in_quote;
        }
        if ch == ';' && !in_quote {
            out.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur);
    }
    out
}

fn subgraph_title(rest: &str) -> String {
    let r = rest.trim();
    let r = match r.find('[') {
        Some(open) if r.ends_with(']') && open + 1 < r.len() => &r[open + 1..r.len() - 1],
        _ => r,
    };
    r.trim().trim_matches('"').trim().to_string()
}

fn clean_label(raw: &str, fallback: &str) -> String {
    let mut t = raw.trim();
    if t.len() >= 2 && t.starts_with('"') && t.ends_with('"') {
        t = &t[1..t.len() - 1];
    }
    let t = t
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
        .replace("<br>", "\n");
    let t = t.trim();
    if t.is_empty() {
        fallback.to_string()
    } else {
        t.to_string()
    }
}

fn is_ignored_stmt(lower: &str) -> bool {
    let first = lower.split_whitespace().next().unwrap_or("");
    matches!(
        first,
        "classdef"
            | "class"
            | "style"
            | "linkstyle"
            | "click"
            | "direction"
            | "acctitle"
            | "accdescr"
            | "callback"
    )
}

/// Find `close` starting at `start`, ignoring occurrences inside double quotes.
fn find_closer(c: &[char], start: usize, close: &[char]) -> Option<usize> {
    let mut i = start;
    let mut in_quote = false;
    while i < c.len() {
        let ch = c[i];
        if ch == '"' {
            in_quote = !in_quote;
            i += 1;
            continue;
        }
        if !in_quote && i + close.len() <= c.len() && c[i..i + close.len()] == *close {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn parse_node_id(c: &[char], pos: &mut usize) -> Option<String> {
    skip_ws(c, pos);
    let start = *pos;
    while *pos < c.len() && (c[*pos].is_ascii_alphanumeric() || c[*pos] == '_') {
        *pos += 1;
    }
    if *pos == start {
        None
    } else {
        Some(c[start..*pos].iter().collect())
    }
}

fn parse_node(c: &[char], pos: &mut usize, fc: &mut Flowchart) -> Result<usize, ()> {
    let id = parse_node_id(c, pos).ok_or(())?;
    skip_ws(c, pos);
    let mut shape = NodeShape::Rect;
    let mut explicit = false;
    let mut label: Option<String> = None;
    if let Some(&ch) = c.get(*pos) {
        if ch == '(' {
            if c.get(*pos + 1) == Some(&'[') {
                if let Some(end) = find_closer(c, *pos + 2, &[']', ')']) {
                    let raw: String = c[*pos + 2..end].iter().collect();
                    label = Some(clean_label(&raw, &id));
                    shape = NodeShape::Stadium;
                    explicit = true;
                    *pos = end + 2;
                }
            } else if c.get(*pos + 1) == Some(&'(') {
                if let Some(end) = find_closer(c, *pos + 2, &[')', ')']) {
                    let raw: String = c[*pos + 2..end].iter().collect();
                    label = Some(clean_label(&raw, &id));
                    shape = NodeShape::Circle;
                    explicit = true;
                    *pos = end + 2;
                }
            } else if let Some(end) = find_closer(c, *pos + 1, &[')']) {
                let raw: String = c[*pos + 1..end].iter().collect();
                label = Some(clean_label(&raw, &id));
                shape = NodeShape::Round;
                explicit = true;
                *pos = end + 1;
            }
        } else if ch == '[' {
            if c.get(*pos + 1) == Some(&'[') {
                if let Some(end) = find_closer(c, *pos + 2, &[']', ']']) {
                    let raw: String = c[*pos + 2..end].iter().collect();
                    label = Some(clean_label(&raw, &id));
                    shape = NodeShape::Subroutine;
                    explicit = true;
                    *pos = end + 2;
                }
            } else if c.get(*pos + 1) == Some(&'(') {
                if let Some(end) = find_closer(c, *pos + 2, &[')', ']']) {
                    let raw: String = c[*pos + 2..end].iter().collect();
                    label = Some(clean_label(&raw, &id));
                    shape = NodeShape::Cylinder;
                    explicit = true;
                    *pos = end + 2;
                }
            } else if let Some(end) = find_closer(c, *pos + 1, &[']']) {
                let raw: String = c[*pos + 1..end].iter().collect();
                label = Some(clean_label(&raw, &id));
                shape = NodeShape::Rect;
                explicit = true;
                *pos = end + 1;
            }
        } else if ch == '{' {
            if c.get(*pos + 1) == Some(&'{') {
                if let Some(end) = find_closer(c, *pos + 2, &['}', '}']) {
                    let raw: String = c[*pos + 2..end].iter().collect();
                    label = Some(clean_label(&raw, &id));
                    shape = NodeShape::Hexagon;
                    explicit = true;
                    *pos = end + 2;
                }
            } else if let Some(end) = find_closer(c, *pos + 1, &['}']) {
                let raw: String = c[*pos + 1..end].iter().collect();
                label = Some(clean_label(&raw, &id));
                shape = NodeShape::Diamond;
                explicit = true;
                *pos = end + 1;
            }
        } else if ch == '>' {
            if let Some(end) = find_closer(c, *pos + 1, &[']']) {
                let raw: String = c[*pos + 1..end].iter().collect();
                label = Some(clean_label(&raw, &id));
                shape = NodeShape::Asymmetric;
                explicit = true;
                *pos = end + 1;
            }
        }
    }
    if let Some(existing) = fc.nodes.iter().position(|n| n.id == id) {
        if explicit {
            fc.nodes[existing].label = label.unwrap_or_else(|| id.clone());
            fc.nodes[existing].shape = shape;
        }
        Ok(existing)
    } else {
        let lbl = label.unwrap_or_else(|| id.clone());
        fc.nodes.push(FlowNode {
            id,
            label: lbl,
            shape,
        });
        Ok(fc.nodes.len() - 1)
    }
}

fn parse_link_inner(c: &[char], pos: &mut usize) -> Option<(EdgeStyle, EdgeHead, Option<String>)> {
    let i = *pos;
    let n = c.len();
    let first = *c.get(i)?;
    if first == '~' {
        if c.get(i + 1) == Some(&'~') && c.get(i + 2) == Some(&'~') {
            let mut j = i + 3;
            while c.get(j) == Some(&'~') {
                j += 1;
            }
            *pos = j;
            return Some((EdgeStyle::Invisible, EdgeHead::None, None));
        }
        return None;
    }
    if first == '-' {
        if c.get(i + 1) == Some(&'.') {
            if c.get(i + 2) == Some(&'-') && c.get(i + 3) == Some(&'>') {
                *pos = i + 4;
                return Some((EdgeStyle::Dotted, EdgeHead::Arrow, None));
            }
            if c.get(i + 2) == Some(&'-') && c.get(i + 3) != Some(&'-') {
                *pos = i + 3;
                return Some((EdgeStyle::Dotted, EdgeHead::None, None));
            }
            // `-. text .->` / `-. text .-`
            let mut j = i + 2;
            while j + 1 < n {
                if c[j] == '.' && c[j + 1] == '-' {
                    let text: String = c[i + 2..j].iter().collect();
                    let t = text.trim();
                    if !t.is_empty() {
                        let (head, end) = if c.get(j + 2) == Some(&'>') {
                            (EdgeHead::Arrow, j + 3)
                        } else {
                            (EdgeHead::None, j + 2)
                        };
                        *pos = end;
                        return Some((EdgeStyle::Dotted, head, Some(t.to_string())));
                    }
                }
                j += 1;
            }
            return None;
        }
        if c.get(i + 1) == Some(&'-') {
            if c.get(i + 2) == Some(&'-') && c.get(i + 3) == Some(&'>') {
                *pos = i + 4;
                return Some((EdgeStyle::Solid, EdgeHead::Arrow, None));
            }
            if c.get(i + 2) == Some(&'>') {
                *pos = i + 3;
                return Some((EdgeStyle::Solid, EdgeHead::Arrow, None));
            }
            if c.get(i + 2) == Some(&'-') {
                *pos = i + 3;
                return Some((EdgeStyle::Solid, EdgeHead::None, None));
            }
            if c.get(i + 2) == Some(&'o') {
                *pos = i + 3;
                return Some((EdgeStyle::Solid, EdgeHead::Circle, None));
            }
            if c.get(i + 2) == Some(&'x') {
                *pos = i + 3;
                return Some((EdgeStyle::Solid, EdgeHead::Cross, None));
            }
            // `-- text -->`, `-- text ---`, `-- text --o`, `-- text --x`
            let mut j = i + 2;
            while j + 1 < n {
                if c[j] == '-' {
                    if c[j + 1] == '>' {
                        let t: String = c[i + 2..j].iter().collect();
                        let t = t.trim();
                        if !t.is_empty() {
                            *pos = j + 2;
                            return Some((EdgeStyle::Solid, EdgeHead::Arrow, Some(t.to_string())));
                        }
                    } else if c[j + 1] == '-' {
                        let term = match c.get(j + 2) {
                            Some('>') => Some((EdgeHead::Arrow, j + 3)),
                            Some('-') => Some((EdgeHead::None, j + 3)),
                            Some('o') => Some((EdgeHead::Circle, j + 3)),
                            Some('x') => Some((EdgeHead::Cross, j + 3)),
                            _ => None,
                        };
                        if let Some((head, end)) = term {
                            let t: String = c[i + 2..j].iter().collect();
                            let t = t.trim();
                            if !t.is_empty() {
                                *pos = end;
                                return Some((EdgeStyle::Solid, head, Some(t.to_string())));
                            }
                        }
                    }
                }
                j += 1;
            }
            return None;
        }
        return None;
    }
    if first == '=' {
        if c.get(i + 1) == Some(&'=') {
            if c.get(i + 2) == Some(&'>') {
                *pos = i + 3;
                return Some((EdgeStyle::Thick, EdgeHead::Arrow, None));
            }
            if c.get(i + 2) == Some(&'=') {
                *pos = i + 3;
                return Some((EdgeStyle::Thick, EdgeHead::None, None));
            }
            if c.get(i + 2) == Some(&'o') {
                *pos = i + 3;
                return Some((EdgeStyle::Thick, EdgeHead::Circle, None));
            }
            if c.get(i + 2) == Some(&'x') {
                *pos = i + 3;
                return Some((EdgeStyle::Thick, EdgeHead::Cross, None));
            }
            let mut j = i + 2;
            while j < n {
                if c[j] == '=' && c.get(j + 1) == Some(&'=') {
                    let term = match c.get(j + 2) {
                        Some('>') => Some((EdgeHead::Arrow, j + 3)),
                        Some('=') => Some((EdgeHead::None, j + 3)),
                        Some('o') => Some((EdgeHead::Circle, j + 3)),
                        Some('x') => Some((EdgeHead::Cross, j + 3)),
                        _ => None,
                    };
                    if let Some((head, end)) = term {
                        let t: String = c[i + 2..j].iter().collect();
                        let t = t.trim();
                        if !t.is_empty() {
                            *pos = end;
                            return Some((EdgeStyle::Thick, head, Some(t.to_string())));
                        }
                    }
                }
                j += 1;
            }
        }
        return None;
    }
    None
}

fn parse_link(c: &[char], pos: &mut usize) -> Option<(EdgeStyle, EdgeHead, Option<String>)> {
    let mut res = parse_link_inner(c, pos)?;
    if c.get(*pos) == Some(&'|') {
        let mut j = *pos + 1;
        let mut label = String::new();
        while j < c.len() && c[j] != '|' {
            label.push(c[j]);
            j += 1;
        }
        if j < c.len() {
            let t = label.trim();
            if !t.is_empty() && res.2.is_none() {
                res.2 = Some(t.to_string());
            }
            *pos = j + 1;
        }
    }
    Some(res)
}

fn parse_node_group(c: &[char], pos: &mut usize, fc: &mut Flowchart) -> Result<Vec<usize>, ()> {
    let mut nodes = Vec::new();
    loop {
        skip_ws(c, pos);
        let idx = parse_node(c, pos, fc)?;
        nodes.push(idx);
        skip_ws(c, pos);
        if c.get(*pos) == Some(&'&') {
            *pos += 1;
            continue;
        }
        break;
    }
    Ok(nodes)
}

fn parse_stmt(s: &str, fc: &mut Flowchart) -> Result<Vec<usize>, ()> {
    let c: Vec<char> = s.chars().collect();
    let mut pos = 0usize;
    skip_ws(&c, &mut pos);
    if pos >= c.len() {
        return Err(());
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut links: Vec<(EdgeStyle, EdgeHead, Option<String>)> = Vec::new();
    loop {
        let group = parse_node_group(&c, &mut pos, fc)?;
        groups.push(group);
        skip_ws(&c, &mut pos);
        if pos >= c.len() {
            break;
        }
        if let Some(link) = parse_link(&c, &mut pos) {
            links.push(link);
            skip_ws(&c, &mut pos);
            if pos >= c.len() {
                return Ok(groups.into_iter().flatten().collect());
            }
            continue;
        }
        break;
    }
    let mut used: Vec<usize> = groups.iter().flatten().copied().collect();
    used.dedup();
    for i in 0..links.len() {
        let (style, head, label) = &links[i];
        if i + 1 >= groups.len() {
            break;
        }
        for &u in &groups[i] {
            for &v in &groups[i + 1] {
                fc.edges.push(FlowEdge {
                    from: u,
                    to: v,
                    label: label.clone(),
                    style: *style,
                    head: *head,
                });
            }
        }
    }
    Ok(used)
}

fn parse_flowchart(src: &str) -> Result<Flowchart, String> {
    let mut fc = Flowchart {
        nodes: Vec::new(),
        edges: Vec::new(),
        subgraphs: Vec::new(),
        dir: RankDir::TD,
    };
    let mut open: Vec<usize> = Vec::new();
    let mut saw_header = false;
    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        for stmt in split_statements(line) {
            let s = stmt.trim();
            if s.is_empty() {
                continue;
            }
            let lower = s.to_ascii_lowercase();
            if !saw_header {
                let mut it = lower.split_whitespace();
                let kw = it.next().unwrap_or("");
                if kw == "flowchart" || kw == "graph" {
                    saw_header = true;
                    fc.dir = match it.next() {
                        Some("lr") => RankDir::LR,
                        Some("rl") => RankDir::RL,
                        Some("bt") => RankDir::BT,
                        _ => RankDir::TD,
                    };
                    continue;
                }
                return Err("missing flowchart header".into());
            }
            if lower == "subgraph"
                || lower.starts_with("subgraph ")
                || lower.starts_with("subgraph\t")
                || lower.starts_with("subgraph[")
            {
                let rest = s.get(8..).unwrap_or("").trim();
                fc.subgraphs.push(Subgraph {
                    title: subgraph_title(rest),
                    members: Vec::new(),
                });
                open.push(fc.subgraphs.len() - 1);
                continue;
            }
            if lower == "end" {
                open.pop();
                continue;
            }
            if is_ignored_stmt(&lower) {
                continue;
            }
            if let Ok(ids) = parse_stmt(s, &mut fc) {
                for &sg in &open {
                    if sg < fc.subgraphs.len() {
                        for &id in &ids {
                            if !fc.subgraphs[sg].members.contains(&id) {
                                fc.subgraphs[sg].members.push(id);
                            }
                        }
                    }
                }
            }
        }
    }
    if !saw_header {
        return Err("missing flowchart header".into());
    }
    if fc.nodes.is_empty() {
        return Err("flowchart has no nodes".into());
    }
    Ok(fc)
}

// ---------------------------------------------------------------------------
// Flowchart layout (pure)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct FlowNodeBox {
    rect: Rect,
    label: String,
    shape: NodeShape,
}

#[derive(Debug, Clone)]
struct FlowEdgeDraw {
    points: Vec<Pos2>,
    style: EdgeStyle,
    head: EdgeHead,
    label: Option<(String, Pos2, Vec2)>,
}

#[derive(Debug, Clone)]
struct SubgraphDraw {
    rect: Rect,
    title: String,
}

#[derive(Debug, Clone)]
struct FlowLayout {
    width: f32,
    height: f32,
    nodes: Vec<FlowNodeBox>,
    edges: Vec<FlowEdgeDraw>,
    subgraphs: Vec<SubgraphDraw>,
}

/// Distance from a node center to its boundary along unit direction `n`.
fn boundary_scale(shape: NodeShape, hw: f32, hh: f32, n: Vec2) -> f32 {
    let hw = hw.max(1.0);
    let hh = hh.max(1.0);
    let ax = n.x.abs();
    let ay = n.y.abs();
    match shape {
        NodeShape::Diamond => {
            let d = ax / hw + ay / hh;
            if d > 1e-6 {
                1.0 / d
            } else {
                hw.min(hh)
            }
        }
        NodeShape::Circle => hw.min(hh),
        _ => {
            let tx = if ax > 1e-6 { hw / ax } else { f32::INFINITY };
            let ty = if ay > 1e-6 { hh / ay } else { f32::INFINITY };
            tx.min(ty)
        }
    }
}

fn layout_flowchart(fc: &Flowchart, font_px: f32, measure: Measure) -> FlowLayout {
    let n = fc.nodes.len();
    if n == 0 {
        return FlowLayout {
            width: 2.0 * PAD,
            height: 2.0 * PAD,
            nodes: Vec::new(),
            edges: Vec::new(),
            subgraphs: Vec::new(),
        };
    }

    // Node sizes from measured text.
    let mut sizes: Vec<Vec2> = Vec::with_capacity(n);
    for node in &fc.nodes {
        let ts = measure(&node.label, font_px);
        let tw = if ts.x.is_finite() { ts.x.max(0.0) } else { 0.0 };
        let th = if ts.y.is_finite() {
            ts.y.max(0.0)
        } else {
            font_px * 1.3
        };
        let mut w = (tw + 2.0 * NODE_PAD_X).max(MIN_NODE_W);
        let mut h = (th + 2.0 * NODE_PAD_Y).max(30.0);
        match node.shape {
            NodeShape::Diamond => {
                h = (h * 1.5).max(40.0);
                let ratio = (1.0 - th / h).max(0.25);
                w = w.max((tw + 14.0) / ratio);
            }
            NodeShape::Circle => {
                let d = w.max(h).max(52.0);
                w = d;
                h = d;
            }
            NodeShape::Cylinder => h += 9.0,
            NodeShape::Hexagon => w += 18.0,
            NodeShape::Subroutine => w += 12.0,
            NodeShape::Asymmetric => w += 12.0,
            _ => {}
        }
        sizes.push(vec2(w, h));
    }

    // Cycle breaking: iterative DFS, edges to gray nodes are back edges.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (ei, e) in fc.edges.iter().enumerate() {
        if e.from != e.to && e.from < n && e.to < n {
            adj[e.from].push(ei);
        }
    }
    let mut state = vec![0u8; n];
    let mut is_back = vec![false; fc.edges.len()];
    for start in 0..n {
        if state[start] != 0 {
            continue;
        }
        state[start] = 1;
        let mut stack: Vec<(usize, usize)> = vec![(start, 0)];
        while let Some(&(u, idx)) = stack.last() {
            if idx < adj[u].len() {
                if let Some(top) = stack.last_mut() {
                    top.1 += 1;
                }
                let ei = adj[u][idx];
                let v = fc.edges[ei].to;
                match state[v] {
                    0 => {
                        state[v] = 1;
                        stack.push((v, 0));
                    }
                    1 => is_back[ei] = true,
                    _ => {}
                }
            } else {
                state[u] = 2;
                stack.pop();
            }
        }
    }

    // Longest-path layering over the remaining DAG (Kahn).
    let mut indeg = vec![0usize; n];
    let mut out: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut preds: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut succs: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (ei, e) in fc.edges.iter().enumerate() {
        if e.from == e.to || is_back[ei] || e.from >= n || e.to >= n {
            continue;
        }
        out[e.from].push(e.to);
        preds[e.to].push(e.from);
        succs[e.from].push(e.to);
        indeg[e.to] += 1;
    }
    let mut rank = vec![0usize; n];
    let mut queue: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
    let mut qh = 0usize;
    while qh < queue.len() {
        let u = queue[qh];
        qh += 1;
        for &v in &out[u] {
            if rank[v] < rank[u] + 1 {
                rank[v] = rank[u] + 1;
            }
            indeg[v] = indeg[v].saturating_sub(1);
            if indeg[v] == 0 {
                queue.push(v);
            }
        }
    }
    let max_rank = rank.iter().copied().max().unwrap_or(0);
    let mut ranks: Vec<Vec<usize>> = vec![Vec::new(); max_rank + 1];
    for i in 0..n {
        ranks[rank[i]].push(i);
    }

    // Order within ranks by neighbor barycenter (two passes).
    let mut pos_in_rank = vec![0usize; n];
    for r in &ranks {
        for (i, &v) in r.iter().enumerate() {
            pos_in_rank[v] = i;
        }
    }
    let sweep = |ranks: &mut Vec<Vec<usize>>,
                 pos_in_rank: &mut Vec<usize>,
                 neighbors: &Vec<Vec<usize>>,
                 rank: &Vec<usize>,
                 down: bool| {
        let len = ranks.len();
        for step in 0..len {
            let r = if down { step } else { len - 1 - step };
            if r == 0 && down || r == len - 1 && !down {
                continue;
            }
            let mut keyed: Vec<(f32, usize)> = ranks[r]
                .iter()
                .map(|&v| {
                    let ns: Vec<f32> = neighbors[v]
                        .iter()
                        .copied()
                        .filter(|&p| {
                            if down {
                                rank[p] < rank[v]
                            } else {
                                rank[p] > rank[v]
                            }
                        })
                        .map(|p| pos_in_rank[p] as f32)
                        .collect();
                    let b = if ns.is_empty() {
                        pos_in_rank[v] as f32
                    } else {
                        ns.iter().sum::<f32>() / ns.len() as f32
                    };
                    (b, v)
                })
                .collect();
            keyed.sort_by(|a, b| {
                a.0.partial_cmp(&b.0)
                    .unwrap_or(Ordering::Equal)
                    .then(a.1.cmp(&b.1))
            });
            ranks[r] = keyed.into_iter().map(|(_, v)| v).collect();
            for (i, &v) in ranks[r].iter().enumerate() {
                pos_in_rank[v] = i;
            }
        }
    };
    sweep(&mut ranks, &mut pos_in_rank, &preds, &rank, true);
    sweep(&mut ranks, &mut pos_in_rank, &succs, &rank, false);

    // Positions: rank axis is main, in-rank spread is cross.
    let vertical = matches!(fc.dir, RankDir::TD | RankDir::BT);
    let mut centers: Vec<Pos2> = vec![Pos2::ZERO; n];
    let mut main_cursor = 0.0f32;
    for r in &ranks {
        if r.is_empty() {
            continue;
        }
        let mut band = 0.0f32;
        for &v in r {
            band = band.max(if vertical { sizes[v].y } else { sizes[v].x });
        }
        let mut total_cross = 0.0f32;
        for (i, &v) in r.iter().enumerate() {
            total_cross += if vertical { sizes[v].x } else { sizes[v].y };
            if i + 1 < r.len() {
                total_cross += NODE_GAP;
            }
        }
        let mut cross_cursor = -total_cross / 2.0;
        for &v in r {
            let cs = if vertical { sizes[v].x } else { sizes[v].y };
            let cc = cross_cursor + cs / 2.0;
            let mc = main_cursor + band / 2.0;
            centers[v] = if vertical { pos2(cc, mc) } else { pos2(mc, cc) };
            cross_cursor += cs + NODE_GAP;
        }
        main_cursor += band + RANK_GAP;
    }
    let mut rects: Vec<Rect> = (0..n)
        .map(|i| Rect::from_center_size(centers[i], sizes[i]))
        .collect();

    // Reverse direction by mirroring the layout.
    if matches!(fc.dir, RankDir::BT | RankDir::RL) {
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for r in &rects {
            min_x = min_x.min(r.min.x);
            max_x = max_x.max(r.max.x);
            min_y = min_y.min(r.min.y);
            max_y = max_y.max(r.max.y);
        }
        for r in &mut rects {
            let c = r.center();
            let nc = if matches!(fc.dir, RankDir::BT) {
                pos2(c.x, min_y + max_y - c.y)
            } else {
                pos2(min_x + max_x - c.x, c.y)
            };
            *r = Rect::from_center_size(nc, r.size());
        }
    }

    // Edge geometry.
    let mut edges: Vec<FlowEdgeDraw> = Vec::new();
    for e in &fc.edges {
        if e.style == EdgeStyle::Invisible || e.from >= n || e.to >= n {
            continue;
        }
        if e.from == e.to {
            let r = rects[e.from];
            let cy = r.center().y;
            let x = r.right();
            let start = pos2(x, cy - 8.0);
            let c1 = pos2(x + 34.0, cy - 26.0);
            let c2 = pos2(x + 34.0, cy + 22.0);
            let end = pos2(x, cy + 8.0);
            let mut pts = Vec::with_capacity(17);
            for i in 0..=16 {
                pts.push(cubic(start, c1, c2, end, i as f32 / 16.0));
            }
            let label = e.label.as_ref().and_then(|t| {
                if t.trim().is_empty() {
                    None
                } else {
                    let sz = measure(t, (font_px - 1.0).max(8.0));
                    Some((t.clone(), pos2(x + 42.0 + sz.x / 2.0, cy), sz))
                }
            });
            edges.push(FlowEdgeDraw {
                points: pts,
                style: e.style,
                head: e.head,
                label,
            });
        } else {
            let r0 = rects[e.from];
            let r1 = rects[e.to];
            let c0 = r0.center();
            let c1 = r1.center();
            let d = c1 - c0;
            let len = d.length();
            if len < 0.001 || !len.is_finite() {
                continue;
            }
            let nrm = d / len;
            let s_from = boundary_scale(
                fc.nodes[e.from].shape,
                r0.width() / 2.0,
                r0.height() / 2.0,
                nrm,
            ) + 1.0;
            let s_to = boundary_scale(
                fc.nodes[e.to].shape,
                r1.width() / 2.0,
                r1.height() / 2.0,
                nrm,
            ) + 1.0;
            let start = c0 + nrm * s_from.min(len * 0.45);
            let tip = c1 - nrm * s_to.min(len * 0.45);
            let label = e.label.as_ref().and_then(|t| {
                if t.trim().is_empty() {
                    None
                } else {
                    let sz = measure(t, (font_px - 1.0).max(8.0));
                    Some((
                        t.clone(),
                        pos2((start.x + tip.x) / 2.0, (start.y + tip.y) / 2.0),
                        sz,
                    ))
                }
            });
            edges.push(FlowEdgeDraw {
                points: vec![start, tip],
                style: e.style,
                head: e.head,
                label,
            });
        }
    }

    // Subgraph containers around member nodes.
    let mut subgraphs: Vec<SubgraphDraw> = Vec::new();
    for sg in &fc.subgraphs {
        let mut min = pos2(f32::INFINITY, f32::INFINITY);
        let mut max = pos2(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut any = false;
        for &m in &sg.members {
            if m < n {
                let r = rects[m];
                min.x = min.x.min(r.min.x);
                min.y = min.y.min(r.min.y);
                max.x = max.x.max(r.max.x);
                max.y = max.y.max(r.max.y);
                any = true;
            }
        }
        if !any {
            continue;
        }
        let title_h = if sg.title.trim().is_empty() {
            0.0
        } else {
            font_px + 8.0
        };
        subgraphs.push(SubgraphDraw {
            rect: Rect::from_min_max(
                pos2(min.x - 16.0, min.y - 12.0 - title_h),
                pos2(max.x + 16.0, max.y + 14.0),
            ),
            title: sg.title.clone(),
        });
    }

    // Normalize bounds so min x/y == PAD.
    let mut bmin = pos2(f32::INFINITY, f32::INFINITY);
    let mut bmax = pos2(f32::NEG_INFINITY, f32::NEG_INFINITY);
    let mut grow = |p: Pos2| {
        if p.x.is_finite() && p.y.is_finite() {
            bmin.x = bmin.x.min(p.x);
            bmin.y = bmin.y.min(p.y);
            bmax.x = bmax.x.max(p.x);
            bmax.y = bmax.y.max(p.y);
        }
    };
    for r in &rects {
        grow(r.min);
        grow(r.max);
    }
    for e in &edges {
        for p in &e.points {
            grow(*p);
        }
        if let Some((_, c, sz)) = &e.label {
            grow(pos2(c.x - sz.x / 2.0 - 2.0, c.y - sz.y / 2.0 - 2.0));
            grow(pos2(c.x + sz.x / 2.0 + 2.0, c.y + sz.y / 2.0 + 2.0));
        }
    }
    for sg in &subgraphs {
        grow(sg.rect.min);
        grow(sg.rect.max);
    }
    if !bmin.x.is_finite() || !bmin.y.is_finite() || !bmax.x.is_finite() || !bmax.y.is_finite() {
        bmin = pos2(0.0, 0.0);
        bmax = pos2(1.0, 1.0);
    }
    let shift = vec2(PAD - bmin.x, PAD - bmin.y);
    let width = (bmax.x - bmin.x + 2.0 * PAD).max(2.0 * PAD);
    let height = (bmax.y - bmin.y + 2.0 * PAD).max(2.0 * PAD);
    for r in &mut rects {
        *r = Rect::from_min_max(r.min + shift, r.max + shift);
    }
    for e in &mut edges {
        for p in &mut e.points {
            *p += shift;
        }
        if let Some((_, c, _)) = &mut e.label {
            *c += shift;
        }
    }
    for sg in &mut subgraphs {
        sg.rect = Rect::from_min_max(sg.rect.min + shift, sg.rect.max + shift);
    }

    let nodes: Vec<FlowNodeBox> = (0..n)
        .map(|i| FlowNodeBox {
            rect: rects[i],
            label: fc.nodes[i].label.clone(),
            shape: fc.nodes[i].shape,
        })
        .collect();

    FlowLayout {
        width,
        height,
        nodes,
        edges,
        subgraphs,
    }
}

// ---------------------------------------------------------------------------
// Flowchart painting
// ---------------------------------------------------------------------------

fn paint_flow(p: &Painter, origin: Pos2, k: f32, layout: &FlowLayout, style: &MermaidStyle) {
    let mp = |x: f32, y: f32| pos2(origin.x + x * k, origin.y + y * k);
    let mr = |r: Rect| {
        Rect::from_min_max(
            pos2(origin.x + r.min.x * k, origin.y + r.min.y * k),
            pos2(origin.x + r.max.x * k, origin.y + r.max.y * k),
        )
    };
    let cr = |px: f32| CornerRadius::same((px * k).round().clamp(0.0, 255.0) as u8);
    let label_px = ((style.font_px - 1.0).max(8.0)) * k;

    // Subgraphs: largest first so nested containers stay visible.
    let mut sgs: Vec<&SubgraphDraw> = layout.subgraphs.iter().collect();
    sgs.sort_by(|a, b| {
        let aa = a.rect.width() * a.rect.height();
        let bb = b.rect.width() * b.rect.height();
        bb.partial_cmp(&aa).unwrap_or(Ordering::Equal)
    });
    for sg in sgs {
        let r = mr(sg.rect);
        p.rect_filled(r, cr(6.0), mix(style.node_fill, style.node_stroke, 0.10));
        p.rect_stroke(
            r,
            cr(6.0),
            Stroke::new((1.2 * k).max(0.6), mix(style.node_fill, style.muted, 0.55)),
            StrokeKind::Inside,
        );
        if !sg.title.trim().is_empty() {
            p.text(
                pos2(r.left() + 8.0 * k, r.top() + 5.0 * k),
                Align2::LEFT_TOP,
                &sg.title,
                FontId::proportional(label_px),
                style.muted,
            );
        }
    }

    // Edges.
    for e in &layout.edges {
        let pts: Vec<Pos2> = e.points.iter().map(|q| mp(q.x, q.y)).collect();
        if pts.len() < 2 {
            continue;
        }
        let width = if e.style == EdgeStyle::Thick {
            2.6
        } else {
            1.5
        } * k;
        let stroke = Stroke::new(width.max(0.5), style.line);
        let tip = *pts.last().unwrap();
        let prev = pts[pts.len() - 2];
        let dir = norm(tip - prev);
        match e.style {
            EdgeStyle::Dotted => {
                for sh in Shape::dashed_line(&pts, stroke, 5.0 * k, 4.0 * k) {
                    p.add(sh);
                }
            }
            _ => {
                if pts.len() == 2 {
                    p.line_segment([pts[0], pts[1]], stroke);
                } else {
                    p.add(Shape::line(pts, stroke));
                }
            }
        }
        match e.head {
            EdgeHead::Arrow => {
                let perp = vec2(-dir.y, dir.x);
                let base = tip - dir * (10.0 * k);
                let tri = vec![tip, base + perp * (4.5 * k), base - perp * (4.5 * k)];
                p.add(Shape::convex_polygon(tri, style.line, Stroke::NONE));
            }
            EdgeHead::Circle => {
                let c = tip - dir * (4.0 * k);
                p.circle_filled(c, 4.0 * k, style.node_fill);
                p.circle_stroke(c, 4.0 * k, Stroke::new(width.max(0.5), style.line));
            }
            EdgeHead::Cross => {
                let c = tip - dir * (4.0 * k);
                let perp = vec2(-dir.y, dir.x);
                let rad = 4.5 * k;
                let d1 = norm(dir + perp) * rad;
                let d2 = norm(dir - perp) * rad;
                p.line_segment([c - d1, c + d1], stroke);
                p.line_segment([c - d2, c + d2], stroke);
            }
            EdgeHead::None => {}
        }
        if let Some((text, c, sz)) = &e.label {
            let center = mp(c.x, c.y);
            let patch =
                Rect::from_center_size(center, vec2(sz.x * k + 8.0 * k, sz.y * k + 4.0 * k));
            p.rect_filled(patch, cr(3.0), style.node_fill);
            p.text(
                center,
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(label_px),
                style.text,
            );
        }
    }

    // Nodes.
    for nb in &layout.nodes {
        let r = mr(nb.rect);
        let fill = style.node_fill;
        let strk = Stroke::new((1.5 * k).max(0.6), style.node_stroke);
        let cx = r.center();
        match nb.shape {
            NodeShape::Rect => {
                p.rect_filled(r, cr(4.0), fill);
                p.rect_stroke(r, cr(4.0), strk, StrokeKind::Inside);
            }
            NodeShape::Round => {
                p.rect_filled(r, cr(12.0), fill);
                p.rect_stroke(r, cr(12.0), strk, StrokeKind::Inside);
            }
            NodeShape::Stadium => {
                let rad = cr(nb.rect.height() / 2.0);
                p.rect_filled(r, rad, fill);
                p.rect_stroke(r, rad, strk, StrokeKind::Inside);
            }
            NodeShape::Subroutine => {
                p.rect_filled(r, cr(2.0), fill);
                p.rect_stroke(r, cr(2.0), strk, StrokeKind::Inside);
                let inset = 7.0 * k;
                p.line_segment(
                    [
                        pos2(r.left() + inset, r.top()),
                        pos2(r.left() + inset, r.bottom()),
                    ],
                    strk,
                );
                p.line_segment(
                    [
                        pos2(r.right() - inset, r.top()),
                        pos2(r.right() - inset, r.bottom()),
                    ],
                    strk,
                );
            }
            NodeShape::Cylinder => {
                let rad = cr((nb.rect.width().min(nb.rect.height()) * 0.22).min(14.0));
                p.rect_filled(r, rad, fill);
                p.rect_stroke(r, rad, strk, StrokeKind::Inside);
                let thin = Stroke::new((1.1 * k).max(0.5), style.node_stroke);
                p.line_segment(
                    [
                        pos2(r.left() + 6.0 * k, r.top() + 7.0 * k),
                        pos2(r.right() - 6.0 * k, r.top() + 7.0 * k),
                    ],
                    thin,
                );
                p.line_segment(
                    [
                        pos2(r.left() + 6.0 * k, r.bottom() - 7.0 * k),
                        pos2(r.right() - 6.0 * k, r.bottom() - 7.0 * k),
                    ],
                    thin,
                );
            }
            NodeShape::Circle => {
                let radius = r.width().min(r.height()) / 2.0;
                p.circle_filled(cx, radius, fill);
                p.circle_stroke(cx, radius, strk);
            }
            NodeShape::Diamond => {
                let pts = vec![
                    pos2(cx.x, r.top()),
                    pos2(r.right(), cx.y),
                    pos2(cx.x, r.bottom()),
                    pos2(r.left(), cx.y),
                ];
                p.add(Shape::convex_polygon(pts, fill, strk));
            }
            NodeShape::Hexagon => {
                let inset = nb.rect.width() * 0.15 * k;
                let pts = vec![
                    pos2(r.left(), cx.y),
                    pos2(r.left() + inset, r.top()),
                    pos2(r.right() - inset, r.top()),
                    pos2(r.right(), cx.y),
                    pos2(r.right() - inset, r.bottom()),
                    pos2(r.left() + inset, r.bottom()),
                ];
                p.add(Shape::convex_polygon(pts, fill, strk));
            }
            NodeShape::Asymmetric => {
                let inset = nb.rect.width() * 0.18 * k;
                let pts = vec![
                    pos2(r.left(), cx.y),
                    pos2(r.left() + inset, r.top()),
                    pos2(r.right(), r.top()),
                    pos2(r.right(), r.bottom()),
                    pos2(r.left() + inset, r.bottom()),
                ];
                p.add(Shape::convex_polygon(pts, fill, strk));
            }
        }
        p.text(
            cx,
            Align2::CENTER_CENTER,
            &nb.label,
            FontId::proportional(style.font_px * k),
            style.text,
        );
    }
}

// ---------------------------------------------------------------------------
// Sequence diagram model and parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct SeqParticipant {
    id: String,
    name: String,
    actor: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SeqHead {
    Arrow,
    Open,
    Cross,
    Async,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NotePos {
    Left,
    Right,
    Over,
}

#[derive(Debug, Clone)]
enum SeqRow {
    Message {
        from: usize,
        to: usize,
        text: String,
        dashed: bool,
        head: SeqHead,
        number: Option<usize>,
    },
    Note {
        pos: NotePos,
        a: usize,
        b: Option<usize>,
        text: String,
    },
    BlockStart {
        kind: String,
        label: String,
    },
    BlockElse {
        kw: String,
        label: String,
    },
    BlockEnd,
}

#[derive(Debug, Clone)]
struct SequenceDiagram {
    participants: Vec<SeqParticipant>,
    rows: Vec<SeqRow>,
    autonumber: bool,
}

fn seq_participant(d: &mut SequenceDiagram, id: &str, actor: bool) -> usize {
    if let Some(i) = d.participants.iter().position(|p| p.id == id) {
        if actor {
            d.participants[i].actor = true;
        }
        return i;
    }
    d.participants.push(SeqParticipant {
        id: id.to_string(),
        name: id.to_string(),
        actor,
    });
    d.participants.len() - 1
}

fn parse_participant_decl(rest: &str) -> (String, Option<String>) {
    let lower = rest.to_ascii_lowercase();
    if let Some(pos) = lower.find(" as ") {
        let id = rest[..pos].trim().to_string();
        let name = rest[pos + 4..].trim().trim_matches('"').trim().to_string();
        let name = if name.is_empty() { None } else { Some(name) };
        (id, name)
    } else {
        (rest.trim().trim_matches('"').trim().to_string(), None)
    }
}

fn parse_note(line: &str, d: &mut SequenceDiagram) {
    let rest = line.get(4..).unwrap_or("").trim();
    let (head, text) = match rest.find(':') {
        Some(i) => (rest[..i].trim(), rest[i + 1..].trim().to_string()),
        None => (rest.trim(), String::new()),
    };
    let hl = head.to_ascii_lowercase();
    if hl.starts_with("left of ") {
        let name = head.get(8..).unwrap_or("").trim();
        if name.is_empty() {
            return;
        }
        let a = seq_participant(d, name, false);
        d.rows.push(SeqRow::Note {
            pos: NotePos::Left,
            a,
            b: None,
            text,
        });
    } else if hl.starts_with("right of ") {
        let name = head.get(9..).unwrap_or("").trim();
        if name.is_empty() {
            return;
        }
        let a = seq_participant(d, name, false);
        d.rows.push(SeqRow::Note {
            pos: NotePos::Right,
            a,
            b: None,
            text,
        });
    } else if hl.starts_with("over ") {
        let names = head.get(5..).unwrap_or("").trim();
        let (n1, n2) = match names.split_once(',') {
            Some((x, y)) => (x.trim(), Some(y.trim())),
            None => (names, None),
        };
        if n1.is_empty() {
            return;
        }
        let a = seq_participant(d, n1, false);
        let b = n2
            .filter(|s| !s.is_empty())
            .map(|s| seq_participant(d, s, false));
        d.rows.push(SeqRow::Note {
            pos: NotePos::Over,
            a,
            b,
            text,
        });
    }
}

fn parse_message(line: &str) -> Option<(String, String, String, bool, SeqHead)> {
    let (left, text) = match line.find(':') {
        Some(i) => (&line[..i], line[i + 1..].trim()),
        None => (line, ""),
    };
    let arrows = ["-->>", "->>", "--x", "-x", "--)", "-)", "-->", "->"];
    let mut found: Option<(usize, &str)> = None;
    let mut i = 0usize;
    while i < left.len() {
        if !left.is_char_boundary(i) {
            i += 1;
            continue;
        }
        let mut hit = None;
        for a in arrows {
            if left[i..].starts_with(a) {
                hit = Some(a);
                break;
            }
        }
        if let Some(a) = hit {
            found = Some((i, a));
            break;
        }
        i += 1;
    }
    let (pos, arrow) = found?;
    let from = left[..pos].trim();
    let to = left[pos + arrow.len()..].trim();
    if from.is_empty() || to.is_empty() {
        return None;
    }
    let dashed = arrow.starts_with("--");
    let head = if arrow.ends_with(">>") {
        SeqHead::Arrow
    } else if arrow.ends_with('x') {
        SeqHead::Cross
    } else if arrow.ends_with(')') {
        SeqHead::Async
    } else {
        SeqHead::Open
    };
    Some((
        from.to_string(),
        to.to_string(),
        text.to_string(),
        dashed,
        head,
    ))
}

fn parse_sequence(src: &str) -> Result<SequenceDiagram, String> {
    let mut d = SequenceDiagram {
        participants: Vec::new(),
        rows: Vec::new(),
        autonumber: false,
    };
    let mut saw_header = false;
    let mut number = 0usize;
    for raw in src.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        if !saw_header {
            if line.eq_ignore_ascii_case("sequenceDiagram") {
                saw_header = true;
                continue;
            }
            return Err("missing sequenceDiagram header".into());
        }
        let lower = line.to_ascii_lowercase();
        if lower == "autonumber" || lower.starts_with("autonumber ") {
            d.autonumber = true;
            continue;
        }
        let first: String = lower.split_whitespace().next().unwrap_or("").to_string();
        match first.as_str() {
            "participant" | "actor" => {
                let actor = first == "actor";
                let rest = line.get(first.len()..).unwrap_or("").trim();
                let (id, name) = parse_participant_decl(rest);
                if id.is_empty() {
                    continue;
                }
                let idx = seq_participant(&mut d, &id, actor);
                if let Some(nm) = name {
                    d.participants[idx].name = nm;
                }
                continue;
            }
            "note" => {
                parse_note(line, &mut d);
                continue;
            }
            "loop" | "alt" | "opt" | "par" | "critical" | "break" | "rect" => {
                let label = line.get(first.len()..).unwrap_or("").trim().to_string();
                d.rows.push(SeqRow::BlockStart { kind: first, label });
                continue;
            }
            "else" | "and" => {
                let label = line.get(first.len()..).unwrap_or("").trim().to_string();
                d.rows.push(SeqRow::BlockElse { kw: first, label });
                continue;
            }
            "end" => {
                d.rows.push(SeqRow::BlockEnd);
                continue;
            }
            "title" | "activate" | "deactivate" | "create" | "destroy" | "link" | "links"
            | "properties" | "details" | "box" => continue,
            _ => {}
        }
        if let Some((from_id, to_id, text, dashed, head)) = parse_message(line) {
            let from = seq_participant(&mut d, &from_id, false);
            let to = seq_participant(&mut d, &to_id, false);
            let num = if d.autonumber {
                number += 1;
                Some(number)
            } else {
                None
            };
            d.rows.push(SeqRow::Message {
                from,
                to,
                text,
                dashed,
                head,
                number: num,
            });
        }
    }
    if !saw_header {
        return Err("missing sequenceDiagram header".into());
    }
    if d.participants.is_empty() {
        return Err("sequence has no participants".into());
    }
    Ok(d)
}

// ---------------------------------------------------------------------------
// Sequence layout (pure)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct SeqParticipantBox {
    rect: Rect,
    name: String,
    actor: bool,
}

#[derive(Debug, Clone)]
struct SeqMessageDraw {
    from_x: f32,
    to_x: f32,
    y: f32,
    text: String,
    text_size: Vec2,
    label_pos: Pos2,
    label_centered: bool,
    dashed: bool,
    head: SeqHead,
    self_loop: bool,
}

#[derive(Debug, Clone)]
struct SeqNoteDraw {
    rect: Rect,
    text: String,
}

#[derive(Debug, Clone)]
struct SeqFrameDraw {
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    label: String,
    dividers: Vec<(f32, String)>,
}

#[derive(Debug, Clone)]
struct SeqLayout {
    width: f32,
    height: f32,
    participants: Vec<SeqParticipantBox>,
    lifelines: Vec<(f32, f32, f32)>,
    messages: Vec<SeqMessageDraw>,
    notes: Vec<SeqNoteDraw>,
    frames: Vec<SeqFrameDraw>,
}

fn layout_sequence(seq: &SequenceDiagram, font_px: f32, measure: Measure) -> SeqLayout {
    let n = seq.participants.len();
    if n == 0 {
        return SeqLayout {
            width: 2.0 * PAD,
            height: 2.0 * PAD,
            participants: Vec::new(),
            lifelines: Vec::new(),
            messages: Vec::new(),
            notes: Vec::new(),
            frames: Vec::new(),
        };
    }

    // Participant boxes across the top.
    let mut widths: Vec<f32> = Vec::with_capacity(n);
    let mut heights: Vec<f32> = Vec::with_capacity(n);
    for part in &seq.participants {
        let ts = measure(&part.name, font_px);
        let tw = if ts.x.is_finite() { ts.x.max(0.0) } else { 0.0 };
        let th = if ts.y.is_finite() {
            ts.y.max(0.0)
        } else {
            font_px * 1.3
        };
        let extra = if part.actor { 16.0 } else { 0.0 };
        widths.push((tw + 28.0 + extra).max(90.0));
        heights.push((th + 18.0).max(36.0));
    }
    let gap = 36.0f32;
    let total_w: f32 = widths.iter().sum::<f32>() + gap * (n as f32 - 1.0);
    let box_h = heights.iter().copied().fold(36.0f32, f32::max);
    let mut cx: Vec<f32> = Vec::with_capacity(n);
    let mut boxes: Vec<SeqParticipantBox> = Vec::with_capacity(n);
    let mut cursor = -total_w / 2.0;
    for i in 0..n {
        cx.push(cursor + widths[i] / 2.0);
        boxes.push(SeqParticipantBox {
            rect: Rect::from_center_size(pos2(cx[i], box_h / 2.0), vec2(widths[i], box_h)),
            name: seq.participants[i].name.clone(),
            actor: seq.participants[i].actor,
        });
        cursor += widths[i] + gap;
    }

    struct Active {
        label: String,
        y0: f32,
        dividers: Vec<(f32, String)>,
        involved: Vec<usize>,
    }
    let mut stack: Vec<Active> = Vec::new();
    let mut frames: Vec<SeqFrameDraw> = Vec::new();
    let mut messages: Vec<SeqMessageDraw> = Vec::new();
    let mut notes: Vec<SeqNoteDraw> = Vec::new();
    let mut y = box_h + 14.0f32;

    let close_block = |act: Active, depth: usize, y1: f32, frames: &mut Vec<SeqFrameDraw>| {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for pi in act.involved.iter().copied() {
            if pi < n {
                lo = lo.min(cx[pi]);
                hi = hi.max(cx[pi]);
            }
        }
        if !lo.is_finite() || !hi.is_finite() {
            lo = cx.iter().copied().fold(f32::INFINITY, f32::min);
            hi = cx.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        }
        let pad = (24.0 - depth as f32 * 4.0).max(8.0);
        frames.push(SeqFrameDraw {
            x0: lo - pad,
            x1: hi + pad,
            y0: act.y0,
            y1,
            label: act.label,
            dividers: act.dividers,
        });
    };

    for row in &seq.rows {
        match row {
            SeqRow::Message {
                from,
                to,
                text,
                dashed,
                head,
                number,
            } => {
                let from = (*from).min(n - 1);
                let to = (*to).min(n - 1);
                let label_text = match number {
                    Some(num) if text.trim().is_empty() => format!("{}.", num),
                    Some(num) => format!("{}. {}", num, text),
                    None => text.clone(),
                };
                let label_text = label_text.trim().to_string();
                let y_msg = y + 22.0;
                let self_loop = from == to;
                let (label_pos, label_centered, text_size) = if label_text.is_empty() {
                    (pos2(0.0, 0.0), true, Vec2::ZERO)
                } else {
                    let sz = measure(&label_text, (font_px - 1.0).max(8.0));
                    if self_loop {
                        (pos2(cx[from] + 38.0, y_msg - 2.0), false, sz)
                    } else {
                        (pos2((cx[from] + cx[to]) / 2.0, y_msg - 6.0), true, sz)
                    }
                };
                messages.push(SeqMessageDraw {
                    from_x: cx[from],
                    to_x: cx[to],
                    y: y_msg,
                    text: label_text,
                    text_size,
                    label_pos,
                    label_centered,
                    dashed: *dashed,
                    head: *head,
                    self_loop,
                });
                for act in stack.iter_mut() {
                    act.involved.push(from);
                    act.involved.push(to);
                }
                y += 40.0;
            }
            SeqRow::Note { pos, a, b, text } => {
                let pa = (*a).min(n - 1);
                let pb = b.map(|v| v.min(n - 1));
                let ts = measure(text, (font_px - 0.5).max(8.0));
                let tw = if ts.x.is_finite() { ts.x.max(0.0) } else { 0.0 };
                let th = if ts.y.is_finite() {
                    ts.y.max(0.0)
                } else {
                    font_px * 1.3
                };
                let mut w = tw + 20.0;
                let h = th + 12.0;
                let center_x = match pos {
                    NotePos::Left => cx[pa] - 10.0 - w / 2.0,
                    NotePos::Right => cx[pa] + 10.0 + w / 2.0,
                    NotePos::Over => match pb {
                        Some(pbi) => {
                            w = w.max((cx[pa] - cx[pbi]).abs() + 50.0);
                            (cx[pa] + cx[pbi]) / 2.0
                        }
                        None => cx[pa],
                    },
                };
                notes.push(SeqNoteDraw {
                    rect: Rect::from_center_size(pos2(center_x, y + h / 2.0), vec2(w, h)),
                    text: text.clone(),
                });
                for act in stack.iter_mut() {
                    act.involved.push(pa);
                    if let Some(pbi) = pb {
                        act.involved.push(pbi);
                    }
                }
                y += h + 12.0;
            }
            SeqRow::BlockStart { kind, label } => {
                let text = if label.trim().is_empty() {
                    kind.clone()
                } else {
                    format!("{} {}", kind, label.trim())
                };
                stack.push(Active {
                    label: text,
                    y0: y,
                    dividers: Vec::new(),
                    involved: Vec::new(),
                });
                y += 20.0;
            }
            SeqRow::BlockElse { kw, label } => {
                if let Some(act) = stack.last_mut() {
                    let text = if label.trim().is_empty() {
                        kw.clone()
                    } else {
                        format!("{} {}", kw, label.trim())
                    };
                    act.dividers.push((y + 6.0, text));
                }
                y += 20.0;
            }
            SeqRow::BlockEnd => {
                if let Some(act) = stack.pop() {
                    let depth = stack.len();
                    close_block(act, depth, y, &mut frames);
                }
                y += 12.0;
            }
        }
    }
    while let Some(act) = stack.pop() {
        let depth = stack.len();
        close_block(act, depth, y, &mut frames);
    }
    let bottom = y + 12.0;

    // Bounds across all elements before shifting.
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = 0.0f32;
    let mut max_y = bottom;
    let mut grow = |x0: f32, y0: f32, x1: f32, y1: f32| {
        if x0.is_finite() && x1.is_finite() {
            min_x = min_x.min(x0);
            max_x = max_x.max(x1);
        }
        if y0.is_finite() && y1.is_finite() {
            min_y = min_y.min(y0);
            max_y = max_y.max(y1);
        }
    };
    for b in &boxes {
        grow(b.rect.min.x, b.rect.min.y, b.rect.max.x, b.rect.max.y);
    }
    for nt in &notes {
        grow(nt.rect.min.x, nt.rect.min.y, nt.rect.max.x, nt.rect.max.y);
    }
    for f in &frames {
        grow(f.x0, f.y0, f.x1, f.y1);
    }
    for m in &messages {
        grow(m.from_x, m.y, m.to_x, m.y);
        if !m.text.is_empty() {
            if m.self_loop {
                grow(
                    m.from_x,
                    m.y - 14.0,
                    m.label_pos.x + m.text_size.x,
                    m.y + 12.0,
                );
            } else {
                grow(
                    m.label_pos.x - m.text_size.x / 2.0,
                    m.label_pos.y - m.text_size.y,
                    m.label_pos.x + m.text_size.x / 2.0,
                    m.label_pos.y,
                );
            }
        }
    }
    if !min_x.is_finite() || !max_x.is_finite() {
        min_x = 0.0;
        max_x = 1.0;
    }
    if !min_y.is_finite() || !max_y.is_finite() {
        min_y = 0.0;
        max_y = 1.0;
    }
    let dx = PAD - min_x;
    let dy = PAD - min_y;
    let width = (max_x - min_x + 2.0 * PAD).max(2.0 * PAD);
    let height = (max_y - min_y + 2.0 * PAD).max(2.0 * PAD);
    let shift = vec2(dx, dy);
    for b in &mut boxes {
        b.rect = Rect::from_min_max(b.rect.min + shift, b.rect.max + shift);
    }
    for nt in &mut notes {
        nt.rect = Rect::from_min_max(nt.rect.min + shift, nt.rect.max + shift);
    }
    for m in &mut messages {
        m.from_x += dx;
        m.to_x += dx;
        m.y += dy;
        m.label_pos += shift;
    }
    for f in &mut frames {
        f.x0 += dx;
        f.x1 += dx;
        f.y0 += dy;
        f.y1 += dy;
        for (d, _) in &mut f.dividers {
            *d += dy;
        }
    }
    let lifelines: Vec<(f32, f32, f32)> = (0..n)
        .map(|i| (cx[i] + dx, box_h + dy, bottom + dy))
        .collect();

    SeqLayout {
        width,
        height,
        participants: boxes,
        lifelines,
        messages,
        notes,
        frames,
    }
}

// ---------------------------------------------------------------------------
// Sequence painting
// ---------------------------------------------------------------------------

fn seq_arrow_head(
    p: &Painter,
    tip: Pos2,
    dir: Vec2,
    head: SeqHead,
    stroke: Stroke,
    k: f32,
    style: &MermaidStyle,
) {
    let dir = norm(dir);
    let perp = vec2(-dir.y, dir.x);
    match head {
        SeqHead::Arrow => {
            let base = tip - dir * (10.0 * k);
            let tri = vec![tip, base + perp * (4.5 * k), base - perp * (4.5 * k)];
            p.add(Shape::convex_polygon(tri, style.line, Stroke::NONE));
        }
        SeqHead::Open | SeqHead::Async => {
            let base = tip - dir * (9.0 * k);
            p.line_segment([tip, base + perp * (4.5 * k)], stroke);
            p.line_segment([tip, base - perp * (4.5 * k)], stroke);
        }
        SeqHead::Cross => {
            let c = tip - dir * (1.0 * k);
            let rad = 4.5 * k;
            let d1 = norm(dir + perp) * rad;
            let d2 = norm(dir - perp) * rad;
            p.line_segment([c - d1, c + d1], stroke);
            p.line_segment([c - d2, c + d2], stroke);
        }
    }
}

fn paint_sequence(p: &Painter, origin: Pos2, k: f32, layout: &SeqLayout, style: &MermaidStyle) {
    let mp = |x: f32, y: f32| pos2(origin.x + x * k, origin.y + y * k);
    let mr = |r: Rect| {
        Rect::from_min_max(
            pos2(origin.x + r.min.x * k, origin.y + r.min.y * k),
            pos2(origin.x + r.max.x * k, origin.y + r.max.y * k),
        )
    };
    let cr = |px: f32| CornerRadius::same((px * k).round().clamp(0.0, 255.0) as u8);
    let label_px = ((style.font_px - 1.0).max(8.0)) * k;

    // Frame backgrounds, largest first.
    let mut frame_order: Vec<&SeqFrameDraw> = layout.frames.iter().collect();
    frame_order.sort_by(|a, b| {
        let aa = (a.x1 - a.x0) * (a.y1 - a.y0);
        let bb = (b.x1 - b.x0) * (b.y1 - b.y0);
        bb.partial_cmp(&aa).unwrap_or(Ordering::Equal)
    });
    for f in &frame_order {
        let r = Rect::from_min_max(mp(f.x0, f.y0), mp(f.x1, f.y1));
        p.rect_filled(r, cr(4.0), mix(style.node_fill, style.node_stroke, 0.06));
    }

    // Lifelines.
    let ll_stroke = Stroke::new((1.2 * k).max(0.5), mix(style.muted, style.line, 0.4));
    for &(x, y0, y1) in &layout.lifelines {
        for sh in Shape::dashed_line(&[mp(x, y0), mp(x, y1)], ll_stroke, 4.5 * k, 4.5 * k) {
            p.add(sh);
        }
    }

    // Frame borders, label chips, and dividers.
    let frame_stroke = Stroke::new((1.2 * k).max(0.5), mix(style.line, style.muted, 0.35));
    for f in &layout.frames {
        let r = Rect::from_min_max(mp(f.x0, f.y0), mp(f.x1, f.y1));
        p.rect_stroke(r, cr(4.0), frame_stroke, StrokeKind::Inside);
        let g = p.layout_no_wrap(f.label.clone(), FontId::proportional(label_px), style.text);
        let chip = Rect::from_min_size(
            pos2(r.left(), r.top()),
            vec2(g.size().x + 14.0 * k, g.size().y + 5.0 * k),
        );
        p.rect_filled(chip, cr(3.0), mix(style.node_fill, style.accent, 0.30));
        p.rect_stroke(
            chip,
            cr(3.0),
            Stroke::new(
                (1.0 * k).max(0.5),
                mix(style.accent, style.node_stroke, 0.4),
            ),
            StrokeKind::Inside,
        );
        p.galley(chip.min + vec2(7.0 * k, 2.5 * k), g, style.text);
        for (dy, dlabel) in &f.dividers {
            let yy = origin.y + dy * k;
            let x0 = origin.x + f.x0 * k;
            let x1 = origin.x + f.x1 * k;
            for sh in Shape::dashed_line(
                &[pos2(x0, yy), pos2(x1, yy)],
                Stroke::new((1.0 * k).max(0.5), frame_stroke.color),
                5.0 * k,
                4.0 * k,
            ) {
                p.add(sh);
            }
            let g2 = p.layout_no_wrap(dlabel.clone(), FontId::proportional(label_px), style.muted);
            let chip2 = Rect::from_min_size(
                pos2(x0 + 8.0 * k, yy - g2.size().y - 6.0 * k),
                vec2(g2.size().x + 10.0 * k, g2.size().y + 4.0 * k),
            );
            p.rect_filled(
                chip2,
                cr(2.0),
                mix(style.node_fill, style.node_stroke, 0.18),
            );
            p.galley(chip2.min + vec2(5.0 * k, 2.0 * k), g2, style.muted);
        }
    }

    // Participant boxes.
    for b in &layout.participants {
        let r = mr(b.rect);
        p.rect_filled(r, cr(6.0), style.node_fill);
        p.rect_stroke(
            r,
            cr(6.0),
            Stroke::new((1.5 * k).max(0.6), style.node_stroke),
            StrokeKind::Inside,
        );
        let cy = r.center().y;
        if b.actor {
            let ix = r.left() + 14.0 * k;
            let hs = Stroke::new((1.4 * k).max(0.6), style.muted);
            p.circle_filled(pos2(ix, cy - 7.0 * k), 3.6 * k, style.muted);
            p.line_segment([pos2(ix, cy - 3.4 * k), pos2(ix, cy + 4.0 * k)], hs);
            p.line_segment(
                [
                    pos2(ix - 5.0 * k, cy - 0.5 * k),
                    pos2(ix + 5.0 * k, cy - 0.5 * k),
                ],
                hs,
            );
            p.line_segment(
                [pos2(ix, cy + 4.0 * k), pos2(ix - 4.5 * k, cy + 11.0 * k)],
                hs,
            );
            p.line_segment(
                [pos2(ix, cy + 4.0 * k), pos2(ix + 4.5 * k, cy + 11.0 * k)],
                hs,
            );
            p.text(
                pos2(r.center().x + 7.0 * k, cy),
                Align2::CENTER_CENTER,
                &b.name,
                FontId::proportional(style.font_px * k),
                style.text,
            );
        } else {
            p.text(
                r.center(),
                Align2::CENTER_CENTER,
                &b.name,
                FontId::proportional(style.font_px * k),
                style.text,
            );
        }
    }

    // Messages.
    let arrow_px = label_px.max(8.0 * k);
    for m in &layout.messages {
        let stroke = Stroke::new((1.5 * k).max(0.6), style.line);
        let x1 = origin.x + m.from_x * k;
        let x2 = origin.x + m.to_x * k;
        let yy = origin.y + m.y * k;
        if m.self_loop {
            let pts = vec![
                pos2(x1, yy - 12.0 * k),
                pos2(x1 + 30.0 * k, yy - 12.0 * k),
                pos2(x1 + 30.0 * k, yy + 8.0 * k),
                pos2(x1, yy + 8.0 * k),
            ];
            if m.dashed {
                for sh in Shape::dashed_line(&pts, stroke, 5.0 * k, 4.0 * k) {
                    p.add(sh);
                }
            } else {
                p.add(Shape::line(pts, stroke));
            }
            seq_arrow_head(
                p,
                pos2(x1, yy + 8.0 * k),
                vec2(-1.0, 0.0),
                m.head,
                stroke,
                k,
                style,
            );
        } else {
            let dir = if x2 >= x1 { 1.0 } else { -1.0 };
            let tip = pos2(x2, yy);
            let end_x = match m.head {
                SeqHead::Arrow => x2 - dir * 9.0 * k,
                _ => x2 - dir * 1.0 * k,
            };
            if m.dashed {
                for sh in
                    Shape::dashed_line(&[pos2(x1, yy), pos2(end_x, yy)], stroke, 5.0 * k, 4.0 * k)
                {
                    p.add(sh);
                }
            } else {
                p.line_segment([pos2(x1, yy), pos2(end_x, yy)], stroke);
            }
            seq_arrow_head(p, tip, vec2(dir, 0.0), m.head, stroke, k, style);
        }
        if !m.text.is_empty() {
            let lp = pos2(origin.x + m.label_pos.x * k, origin.y + m.label_pos.y * k);
            let anchor = if m.label_centered {
                Align2::CENTER_BOTTOM
            } else {
                Align2::LEFT_CENTER
            };
            p.text(
                lp,
                anchor,
                &m.text,
                FontId::proportional(arrow_px),
                style.text,
            );
        }
    }

    // Notes.
    for nt in &layout.notes {
        let r = mr(nt.rect);
        p.rect_filled(r, cr(4.0), mix(style.node_fill, style.muted, 0.20));
        p.rect_stroke(
            r,
            cr(4.0),
            Stroke::new((1.0 * k).max(0.5), mix(style.node_fill, style.muted, 0.60)),
            StrokeKind::Inside,
        );
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            &nt.text,
            FontId::proportional(style.font_px * k),
            style.text,
        );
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

fn show_flow(ui: &mut Ui, fc: &Flowchart, style: &MermaidStyle) -> Response {
    let font_px = sanitize_font_px(style.font_px);
    let layout = {
        let painter = ui.painter();
        let measure = |t: &str, px: f32| -> Vec2 {
            painter
                .layout_no_wrap(t.to_string(), FontId::proportional(px), style.text)
                .size()
        };
        layout_flowchart(fc, font_px, &measure)
    };
    let (k, size) = compute_fit(layout.width, layout.height, ui.available_width());
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut s = *style;
    s.font_px = font_px;
    paint_flow(&painter, rect.min, k, &layout, &s);
    response
}

fn show_sequence(ui: &mut Ui, seq: &SequenceDiagram, style: &MermaidStyle) -> Response {
    let font_px = sanitize_font_px(style.font_px);
    let layout = {
        let painter = ui.painter();
        let measure = |t: &str, px: f32| -> Vec2 {
            painter
                .layout_no_wrap(t.to_string(), FontId::proportional(px), style.text)
                .size()
        };
        layout_sequence(seq, font_px, &measure)
    };
    let (k, size) = compute_fit(layout.width, layout.height, ui.available_width());
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let mut s = *style;
    s.font_px = font_px;
    paint_sequence(&painter, rect.min, k, &layout, &s);
    response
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
        DiagramKind::Flowchart => match parse_flowchart(src) {
            Ok(fc) => show_flow(ui, &fc, style),
            Err(_) => show_card(
                ui,
                "Mermaid · flowchart · parse error",
                Some(src),
                false,
                true,
                style,
            ),
        },
        DiagramKind::Sequence => match parse_sequence(src) {
            Ok(seq) => show_sequence(ui, &seq, style),
            Err(_) => show_card(
                ui,
                "Mermaid · sequenceDiagram · parse error",
                Some(src),
                false,
                true,
                style,
            ),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mock_measure(text: &str, px: f32) -> Vec2 {
        let lines: Vec<&str> = if text.is_empty() {
            vec![""]
        } else {
            text.lines().collect()
        };
        let w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * px * 0.55;
        let h = lines.len().max(1) as f32 * px * 1.25;
        vec2(w, h)
    }

    fn find_node<'a>(fc: &'a Flowchart, id: &str) -> &'a FlowNode {
        fc.nodes.iter().find(|n| n.id == id).unwrap()
    }

    fn has_edge(fc: &Flowchart, from: &str, to: &str) -> bool {
        fc.edges
            .iter()
            .any(|e| fc.nodes[e.from].id == from && fc.nodes[e.to].id == to)
    }

    #[test]
    fn flowchart_parses_nodes_and_shapes() {
        let src = "flowchart TD\n A[Rect] --> B(Round) --> C([Stadium])\n D[[Sub]] --> E[(Cyl)] --> F((Circle))\n G{Diamond} --> H{{Hex}} --> I>Flag]\n J[\"quoted (label)\"]";
        let fc = parse_flowchart(src).unwrap();
        assert_eq!(fc.dir, RankDir::TD);
        assert_eq!(find_node(&fc, "A").label, "Rect");
        assert_eq!(find_node(&fc, "A").shape, NodeShape::Rect);
        assert_eq!(find_node(&fc, "B").shape, NodeShape::Round);
        assert_eq!(find_node(&fc, "C").shape, NodeShape::Stadium);
        assert_eq!(find_node(&fc, "D").shape, NodeShape::Subroutine);
        assert_eq!(find_node(&fc, "E").shape, NodeShape::Cylinder);
        assert_eq!(find_node(&fc, "F").shape, NodeShape::Circle);
        assert_eq!(find_node(&fc, "G").shape, NodeShape::Diamond);
        assert_eq!(find_node(&fc, "H").shape, NodeShape::Hexagon);
        assert_eq!(find_node(&fc, "I").shape, NodeShape::Asymmetric);
        assert_eq!(find_node(&fc, "J").label, "quoted (label)");
        assert_eq!(fc.edges.len(), 6);
    }

    #[test]
    fn flowchart_parses_edges_labels_and_groups() {
        let src = "graph LR\n A & B --> C\n C -->|yes| D\n D -- maybe --> E\n E -. dotted .-> F\n F ==> G\n G ---> H\n H --- I\n A ~~~ H\n A --o B\n A --x C";
        let fc = parse_flowchart(src).unwrap();
        assert_eq!(fc.dir, RankDir::LR);
        assert!(has_edge(&fc, "A", "C") && has_edge(&fc, "B", "C"));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "C"
            && fc.nodes[e.to].id == "D"
            && e.label.as_deref() == Some("yes")));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "D"
            && fc.nodes[e.to].id == "E"
            && e.label.as_deref() == Some("maybe")));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "E"
            && fc.nodes[e.to].id == "F"
            && e.label.as_deref() == Some("dotted")
            && e.style == EdgeStyle::Dotted));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "F"
            && fc.nodes[e.to].id == "G"
            && e.style == EdgeStyle::Thick
            && e.head == EdgeHead::Arrow));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "G"
            && fc.nodes[e.to].id == "H"
            && e.style == EdgeStyle::Solid
            && e.head == EdgeHead::Arrow));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "H"
            && fc.nodes[e.to].id == "I"
            && e.head == EdgeHead::None));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "A"
            && fc.nodes[e.to].id == "H"
            && e.style == EdgeStyle::Invisible));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "A"
            && fc.nodes[e.to].id == "B"
            && e.head == EdgeHead::Circle));
        assert!(fc.edges.iter().any(|e| fc.nodes[e.from].id == "A"
            && fc.nodes[e.to].id == "C"
            && e.head == EdgeHead::Cross));
    }

    #[test]
    fn flowchart_handles_cycles_and_self_loops() {
        let src = "flowchart TD\n A --> B\n B --> C\n C --> A\n C --> C\n B --> B";
        let fc = parse_flowchart(src).unwrap();
        let layout = layout_flowchart(&fc, 14.0, &mock_measure);
        assert_eq!(layout.nodes.len(), 3);
        assert!(layout.width.is_finite() && layout.height.is_finite());
        assert!(layout.width > 0.0 && layout.height > 0.0);
        for n in &layout.nodes {
            assert!(n.rect.min.x.is_finite() && n.rect.min.y.is_finite());
            assert!(n.rect.min.x >= PAD - 0.01 && n.rect.min.y >= PAD - 0.01);
        }
        assert_eq!(layout.edges.len(), 5);
        for e in &layout.edges {
            assert!(e.points.len() >= 2);
            for pt in &e.points {
                assert!(pt.x.is_finite() && pt.y.is_finite());
            }
        }
    }

    #[test]
    fn flowchart_subgraph_collects_members_safely() {
        let src = "flowchart TD\n subgraph Group [My Group]\n  A --> B\n  subgraph inner\n   B --> C\n  end\n end\n C --> D\n classDef bad fill:#f00\n class A bad\n style B fill:#00f\n linkStyle 0 stroke:#f00\n click A \"http://x\"\n direction LR";
        let fc = parse_flowchart(src).unwrap();
        assert_eq!(fc.subgraphs.len(), 2);
        assert_eq!(fc.subgraphs[0].title, "My Group");
        assert_eq!(fc.subgraphs[1].title, "inner");
        assert_eq!(fc.subgraphs[0].members.len(), 3);
        let b = fc.nodes.iter().position(|n| n.id == "B").unwrap();
        assert!(fc.subgraphs[1].members.contains(&b));
        let layout = layout_flowchart(&fc, 14.0, &mock_measure);
        assert_eq!(layout.subgraphs.len(), 2);
        let fc2 = parse_flowchart("graph TD\nsubgraph JustTitle\n A --> B\nend").unwrap();
        assert_eq!(fc2.subgraphs.len(), 1);
        assert_eq!(fc2.subgraphs[0].title, "JustTitle");
        let fc3 = parse_flowchart("flowchart LR\nsubgraph lonely\nend\nA-->B").unwrap();
        let l3 = layout_flowchart(&fc3, 14.0, &mock_measure);
        assert!(l3.subgraphs.is_empty());
    }

    #[test]
    fn flowchart_layout_respects_directions_and_bounds() {
        for (dir, vertical, forward) in [
            ("TD", true, true),
            ("TB", true, true),
            ("BT", true, false),
            ("LR", false, true),
            ("RL", false, false),
        ] {
            let src = format!("flowchart {}\n A --> B --> C", dir);
            let fc = parse_flowchart(&src).unwrap();
            let layout = layout_flowchart(&fc, 14.0, &mock_measure);
            let a = layout
                .nodes
                .iter()
                .find(|n| n.label == "A")
                .unwrap()
                .rect
                .center();
            let c = layout
                .nodes
                .iter()
                .find(|n| n.label == "C")
                .unwrap()
                .rect
                .center();
            if vertical {
                assert!(
                    if forward { c.y > a.y } else { c.y < a.y },
                    "direction {dir}: expected vertical ordering"
                );
            } else {
                assert!(
                    if forward { c.x > a.x } else { c.x < a.x },
                    "direction {dir}: expected horizontal ordering"
                );
            }
            assert!(layout.width.is_finite() && layout.height.is_finite());
            for n in &layout.nodes {
                assert!(n.rect.min.x >= PAD - 0.01 && n.rect.min.y >= PAD - 0.01);
                assert!(n.rect.max.x <= layout.width - PAD + 0.01);
                assert!(n.rect.max.y <= layout.height - PAD + 0.01);
            }
        }
    }

    #[test]
    fn sequence_parses_participants_messages_notes_blocks() {
        let src = "sequenceDiagram\n autonumber\n participant A as Alice\n actor B as Bob\n A->>B: Hello\n B-->>A: Hi there\n A->B: open\n B-->A: open dashed\n A-xB: cross\n A--xB: cross dashed\n A-)B: async\n A--)B: async dashed\n Note left of A: left note\n Note right of B: right note\n Note over A: over one\n Note over A,B: over two\n loop Every minute\n  A->>B: ping\n  alt ok\n   B->>A: pong\n  else fail\n   B->>A: timeout\n  end\n end\n opt maybe\n  A->>B: extra\n end";
        let d = parse_sequence(src).unwrap();
        assert!(d.autonumber);
        assert_eq!(d.participants.len(), 2);
        assert_eq!(d.participants[0].name, "Alice");
        assert!(!d.participants[0].actor);
        assert!(d.participants[1].actor);
        let msgs: Vec<(usize, usize, String, bool, SeqHead, Option<usize>)> = d
            .rows
            .iter()
            .filter_map(|r| match r {
                SeqRow::Message {
                    from,
                    to,
                    text,
                    dashed,
                    head,
                    number,
                } => Some((*from, *to, text.clone(), *dashed, *head, *number)),
                _ => None,
            })
            .collect();
        assert_eq!(msgs.len(), 12);
        assert_eq!(
            msgs[0],
            (0, 1, "Hello".into(), false, SeqHead::Arrow, Some(1))
        );
        assert!(msgs[1].3);
        assert_eq!(msgs[1].4, SeqHead::Arrow);
        assert_eq!(msgs[2].4, SeqHead::Open);
        assert!(msgs[3].3);
        assert_eq!(msgs[4].4, SeqHead::Cross);
        assert!(msgs[5].3);
        assert_eq!(msgs[6].4, SeqHead::Async);
        assert!(msgs[7].3);
        assert_eq!(msgs[11].5, Some(12));
        let notes = d
            .rows
            .iter()
            .filter(|r| matches!(r, SeqRow::Note { .. }))
            .count();
        assert_eq!(notes, 4);
        let starts = d
            .rows
            .iter()
            .filter(|r| matches!(r, SeqRow::BlockStart { .. }))
            .count();
        let ends = d
            .rows
            .iter()
            .filter(|r| matches!(r, SeqRow::BlockEnd))
            .count();
        assert_eq!(starts, 3);
        assert_eq!(ends, 3);
        let d2 =
            parse_sequence("sequenceDiagram\n X->>Y: hi\n Y->>X: yo\n Note over X,Y: n").unwrap();
        assert_eq!(d2.participants.len(), 2);
    }

    #[test]
    fn sequence_layout_bounds_and_blocks() {
        let src = "sequenceDiagram\n participant A as Alice\n participant B as Bob\n A->>B: Hello\n Note over A,B: a note\n loop retry\n  A->>B: again\n  alt ok\n   B->>A: yes\n  else no\n   B->>A: no\n  end\n end\n B->>B: self";
        let d = parse_sequence(src).unwrap();
        let layout = layout_sequence(&d, 14.0, &mock_measure);
        assert_eq!(layout.participants.len(), 2);
        assert_eq!(layout.messages.len(), 5);
        assert_eq!(layout.notes.len(), 1);
        assert_eq!(layout.frames.len(), 2);
        assert_eq!(layout.lifelines.len(), 2);
        assert!(layout.width.is_finite() && layout.height.is_finite());
        assert!(layout.width >= 2.0 * PAD && layout.height >= 2.0 * PAD);
        for p in &layout.participants {
            assert!(p.rect.min.x >= PAD - 0.01 && p.rect.min.y >= PAD - 0.01);
            assert!(p.rect.max.x <= layout.width - PAD + 0.01);
        }
        for nt in &layout.notes {
            assert!(nt.rect.min.x >= PAD - 0.5 && nt.rect.min.y >= PAD - 0.5);
        }
        for f in &layout.frames {
            assert!(f.x0 < f.x1 && f.y0 < f.y1);
            assert!(f.x0.is_finite() && f.y1.is_finite());
        }
        assert!(layout.messages[4].self_loop);
        let alt = layout
            .frames
            .iter()
            .find(|f| f.label.starts_with("alt"))
            .unwrap();
        assert_eq!(alt.dividers.len(), 1);
        assert!(alt.dividers[0].1.starts_with("else"));
    }

    #[test]
    fn unsupported_types_are_detected() {
        for (src, name) in [
            ("classDiagram\n class A", "classDiagram"),
            ("stateDiagram-v2\n [*] --> A", "stateDiagram"),
            ("gantt\n title x", "gantt"),
            ("pie title Pets", "pie"),
            ("erDiagram\n A ||--o{ B : has", "erDiagram"),
            ("journey\n title day", "journey"),
            ("gitGraph\n commit", "gitGraph"),
            ("mindmap\n root", "mindmap"),
        ] {
            match classify(src) {
                DiagramKind::Unsupported(t) => assert_eq!(t, name),
                other => panic!("expected unsupported for {src}: {other:?}"),
            }
        }
    }

    #[test]
    fn empty_and_whitespace_input() {
        assert_eq!(classify(""), DiagramKind::Empty);
        assert_eq!(classify("   \n\t\n"), DiagramKind::Empty);
        assert_eq!(classify("%% only a comment\n"), DiagramKind::Empty);
        assert_eq!(classify("flowchart TD\n A-->B"), DiagramKind::Flowchart);
        assert_eq!(
            classify("%% c\nsequenceDiagram\n A->>B: x"),
            DiagramKind::Sequence
        );
    }

    #[test]
    fn fit_scaling_math() {
        let (k, size) = compute_fit(400.0, 200.0, 800.0);
        assert!((k - 1.0).abs() < 1e-6);
        assert_eq!(size, vec2(400.0, 200.0));
        let (k, size) = compute_fit(800.0, 400.0, 400.0);
        assert!((k - 0.5).abs() < 1e-6);
        assert!((size.x - 400.0).abs() < 1e-4);
        assert!((size.y - 200.0).abs() < 1e-4);
        let (k, size) = compute_fit(300.0, 5000.0, f32::INFINITY);
        assert!((k - 1.0).abs() < 1e-6);
        assert_eq!(size.y, MAX_HEIGHT);
        let (k, size) = compute_fit(0.0, 0.0, 300.0);
        assert!(k.is_finite() && size.x.is_finite() && size.y.is_finite());
        assert!(size.x > 0.0 && size.y > 0.0);
        let (k, _) = compute_fit(1000.0, 100.0, 0.0);
        assert!((k - 1.0).abs() < 1e-6);
        let (k, _) = compute_fit(1000.0, 100.0, f32::NAN);
        assert!((k - 1.0).abs() < 1e-6);
    }

    #[test]
    fn layout_bounds_are_finite_and_non_negative() {
        let fc = parse_flowchart(
            "flowchart LR\n A[Start] --> B{Choice}\n B -->|yes| C([Done])\n B -->|no| A",
        )
        .unwrap();
        let fl = layout_flowchart(&fc, 14.0, &mock_measure);
        assert!(fl.width.is_finite() && fl.height.is_finite());
        assert!(fl.width >= 2.0 * PAD && fl.height >= 2.0 * PAD);
        for n in &fl.nodes {
            assert!(n.rect.min.x >= PAD - 0.01 && n.rect.min.y >= PAD - 0.01);
            assert!(n.rect.max.x <= fl.width - PAD + 0.01);
            assert!(n.rect.max.y <= fl.height - PAD + 0.01);
        }
        for e in &fl.edges {
            for pt in &e.points {
                assert!(pt.x.is_finite() && pt.y.is_finite());
                assert!(pt.x >= 0.0 && pt.y >= 0.0);
            }
        }
        let sd = parse_sequence(
            "sequenceDiagram\n participant A\n participant B\n A->>B: hello\n B-->>A: world",
        )
        .unwrap();
        let sl = layout_sequence(&sd, 14.0, &mock_measure);
        assert!(sl.width.is_finite() && sl.height.is_finite());
        assert!(sl.width >= 2.0 * PAD && sl.height >= 2.0 * PAD);
    }

    #[test]
    fn render_smoke_flowchart() {
        egui::__run_test_ui(|ui| {
            let style = MermaidStyle::default();
            let r = show_mermaid(
                ui,
                "flowchart TD\n A[One] -->|go| B{Two}\n B --> C([Three])\n subgraph G\n  A --> C\n end\n C --> C",
                &style,
            );
            assert!(r.rect.width() > 0.0 && r.rect.height() > 0.0);
        });
    }

    #[test]
    fn render_smoke_sequence() {
        egui::__run_test_ui(|ui| {
            let style = MermaidStyle::default();
            let r = show_mermaid(
                ui,
                "sequenceDiagram\n autonumber\n actor A as Alice\n participant B as Bob\n A->>B: Hello\n Note over A,B: note\n loop retry\n  B-->>A: ok\n else no\n  B->>B: self\n end\n Note left of A: left\n Note right of B: right",
                &style,
            );
            assert!(r.rect.width() > 0.0 && r.rect.height() > 0.0);
        });
    }

    #[test]
    fn render_smoke_unsupported_and_empty_and_parse_error() {
        egui::__run_test_ui(|ui| {
            let style = MermaidStyle::default();
            let r = show_mermaid(ui, "pie title Pets\n \"Dogs\": 40\n \"Cats\": 60", &style);
            assert!(r.rect.width() > 0.0 && r.rect.height() > 0.0);
            let r = show_mermaid(ui, "", &style);
            assert!(r.rect.width() > 0.0 && r.rect.height() > 0.0);
            let r = show_mermaid(ui, "flowchart TD\n subgraph nothing\n end", &style);
            assert!(r.rect.width() > 0.0 && r.rect.height() > 0.0);
        });
    }

    #[test]
    fn arbitrary_inputs_never_panic() {
        let fragments = [
            "flowchart TD\n",
            "flowchart LR\n",
            "sequenceDiagram\n",
            "graph BT\n",
            "A[",
            "A(",
            "A{",
            "A((x))",
            "A-->B",
            "A-- text -->B",
            "A -.-> B",
            "A ==> B",
            "A & B --> C",
            "|label|",
            "subgraph G\n",
            "end\n",
            "participant A as ä\n",
            "Note over A,B: t\n",
            "loop\n",
            "alt\n",
            "else\n",
            "A->>B: hi\n",
            "%% comment\n",
            "classDef red fill:#f00\n",
            "click A call cb()\n",
            "classDiagram\n",
            "😀",
            "\\",
            "\"",
            "{",
            "}",
            "(",
            ")",
            "[",
            "]",
            "-->",
            "\n",
            " ",
        ];
        // Deterministic pseudo-random corpus (LCG).
        let mut seed: u64 = 0x2545F4914F6CDD1D;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        let mut corpus: Vec<String> = Vec::new();
        for _ in 0..250 {
            let len = 1 + next() % 14;
            let mut s = String::new();
            for _ in 0..len {
                s.push_str(fragments[next() % fragments.len()]);
            }
            corpus.push(s);
        }
        // Raw random unicode strings as well.
        for _ in 0..80 {
            let len = next() % 60;
            let s: String = (0..len)
                .map(|_| char::from_u32(0x20 + (next() % 0x5000) as u32).unwrap_or('?'))
                .collect();
            corpus.push(s);
        }
        for src in &corpus {
            let _ = classify(src);
            let _ = parse_flowchart(src);
            let _ = parse_sequence(src);
        }
        egui::__run_test_ui(|ui| {
            let style = MermaidStyle::default();
            for src in corpus.iter().take(60) {
                let r = show_mermaid(ui, src, &style);
                assert!(r.rect.width().is_finite() && r.rect.height().is_finite());
            }
        });
    }

    #[test]
    fn render_smoke_scales_with_available_width() {
        egui::__run_test_ui(|ui| {
            let style = MermaidStyle::default();
            let src = "flowchart LR\n A[Alpha] --> B[Beta] --> C[Gamma] --> D[Delta] --> E[Epsilon]\n A --> E";
            let r = show_mermaid(ui, src, &style);
            assert!(
                r.rect.width() <= ui.available_width() + 1.0 || !ui.available_width().is_finite()
            );
        });
    }
}
