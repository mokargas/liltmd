use std::cmp::Ordering;

use egui::{pos2, vec2, Pos2, Rect, Vec2};

use super::parser::{
    EdgeHead, EdgeStyle, Flowchart, NodeShape, NotePos, RankDir, SeqHead, SeqRow, SequenceDiagram,
};

pub(super) const PAD: f32 = 12.0;
const RANK_GAP: f32 = 56.0;
const NODE_GAP: f32 = 28.0;
pub(super) const NODE_PAD_X: f32 = 14.0;
const NODE_PAD_Y: f32 = 8.0;
const MIN_NODE_W: f32 = 56.0;
pub(super) const MAX_NODE_TEXT_W: f32 = 180.0;
pub(super) const MAX_EDGE_LABEL_W: f32 = 140.0;

type Measure<'a> = &'a dyn Fn(&str, f32) -> Vec2;

fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    let x = u * u * u * p0.x + 3.0 * u * u * t * p1.x + 3.0 * u * t * t * p2.x + t * t * t * p3.x;
    let y = u * u * u * p0.y + 3.0 * u * u * t * p1.y + 3.0 * u * t * t * p2.y + t * t * t * p3.y;
    pos2(x, y)
}

// ---------------------------------------------------------------------------
// Flowchart layout (pure)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(super) struct FlowNodeBox {
    pub(super) rect: Rect,
    pub(super) label: String,
    pub(super) shape: NodeShape,
}

#[derive(Debug, Clone)]
pub(super) struct FlowEdgeDraw {
    pub(super) points: Vec<Pos2>,
    pub(super) style: EdgeStyle,
    pub(super) head: EdgeHead,
    pub(super) label: Option<(String, Pos2, Vec2)>,
}

#[derive(Debug, Clone)]
pub(super) struct SubgraphDraw {
    pub(super) rect: Rect,
    pub(super) title: String,
}

#[derive(Debug, Clone)]
pub(super) struct FlowLayout {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) nodes: Vec<FlowNodeBox>,
    pub(super) edges: Vec<FlowEdgeDraw>,
    pub(super) subgraphs: Vec<SubgraphDraw>,
}

fn wrap_label(label: &str, px: f32, max_w: f32, measure: Measure) -> String {
    let fits = |s: &str| {
        let w = measure(s, px).x;
        !w.is_finite() || w <= max_w
    };
    let mut lines: Vec<String> = Vec::new();
    for raw_line in label.split('\n') {
        if raw_line.trim().is_empty() {
            lines.push(raw_line.to_string());
            continue;
        }
        let mut cur = String::new();
        for word in raw_line.split_whitespace() {
            let candidate = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if fits(&candidate) || (cur.is_empty() && word.chars().count() == 1) {
                cur = candidate;
                continue;
            }
            if !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                if fits(word) {
                    cur = word.to_string();
                    continue;
                }
            }
            let mut chunk = String::new();
            for ch in word.chars() {
                let mut next = chunk.clone();
                next.push(ch);
                if !chunk.is_empty() && !fits(&next) {
                    lines.push(std::mem::take(&mut chunk));
                }
                chunk.push(ch);
            }
            cur = chunk;
        }
        if !cur.is_empty() {
            lines.push(cur);
        }
    }
    lines.join("\n")
}

/// Boundary ports facing the target node: top/bottom for vertical layouts,
/// left/right for horizontal ones.
fn edge_ports(r0: Rect, r1: Rect, vertical: bool) -> (Pos2, Pos2) {
    let c0 = r0.center();
    let c1 = r1.center();
    if vertical {
        if (c1.y - c0.y).abs() >= 0.5 {
            if c1.y > c0.y {
                (pos2(c0.x, r0.bottom()), pos2(c1.x, r1.top()))
            } else {
                (pos2(c0.x, r0.top()), pos2(c1.x, r1.bottom()))
            }
        } else if c1.x >= c0.x {
            (pos2(r0.right(), c0.y), pos2(r1.left(), c1.y))
        } else {
            (pos2(r0.left(), c0.y), pos2(r1.right(), c1.y))
        }
    } else if (c1.x - c0.x).abs() >= 0.5 {
        if c1.x > c0.x {
            (pos2(r0.right(), c0.y), pos2(r1.left(), c1.y))
        } else {
            (pos2(r0.left(), c0.y), pos2(r1.right(), c1.y))
        }
    } else if c1.y >= c0.y {
        (pos2(c0.x, r0.bottom()), pos2(c1.x, r1.top()))
    } else {
        (pos2(c0.x, r0.top()), pos2(c1.x, r1.bottom()))
    }
}

fn rounded_polyline(points: &[Pos2], radius: f32) -> Vec<Pos2> {
    if points.len() <= 2 {
        return points.to_vec();
    }
    let mut out = vec![points[0]];
    for i in 1..points.len() - 1 {
        let prev = points[i - 1];
        let cur = points[i];
        let next = points[i + 1];
        let in_v = cur - prev;
        let out_v = next - cur;
        let in_len = in_v.length();
        let out_len = out_v.length();
        if in_len <= 1e-6 || out_len <= 1e-6 || !in_len.is_finite() || !out_len.is_finite() {
            out.push(cur);
            continue;
        }
        let r = radius.min(in_len * 0.45).min(out_len * 0.45);
        if r <= 0.01 {
            out.push(cur);
            continue;
        }
        let a = cur - in_v / in_len * r;
        let b = cur + out_v / out_len * r;
        for s in 0..=4 {
            let t = s as f32 / 4.0;
            let u = 1.0 - t;
            out.push(pos2(
                u * u * a.x + 2.0 * u * t * cur.x + t * t * b.x,
                u * u * a.y + 2.0 * u * t * cur.y + t * t * b.y,
            ));
        }
    }
    out.push(*points.last().unwrap());
    out
}

fn point_on_polyline(points: &[Pos2], fraction: f32) -> Pos2 {
    if points.is_empty() {
        return Pos2::ZERO;
    }
    if points.len() == 1 {
        return points[0];
    }
    let mut total = 0.0f32;
    for w in points.windows(2) {
        let l = (w[1] - w[0]).length();
        if l.is_finite() {
            total += l;
        }
    }
    if total <= 1e-6 || !total.is_finite() {
        return points[0];
    }
    let target = total * fraction.clamp(0.0, 1.0);
    let mut acc = 0.0f32;
    for w in points.windows(2) {
        let seg = w[1] - w[0];
        let l = seg.length();
        if !l.is_finite() || l <= 1e-6 {
            continue;
        }
        if acc + l >= target {
            let t = ((target - acc) / l).clamp(0.0, 1.0);
            return w[0] + seg * t;
        }
        acc += l;
    }
    *points.last().unwrap()
}

pub(super) fn layout_flowchart(fc: &Flowchart, font_px: f32, measure: Measure) -> FlowLayout {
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

    // Node sizes from measured text, wrapping long labels.
    let mut sizes: Vec<Vec2> = Vec::with_capacity(n);
    let mut wrapped_labels: Vec<String> = Vec::with_capacity(n);
    for node in &fc.nodes {
        let wrapped = wrap_label(&node.label, font_px, MAX_NODE_TEXT_W, measure);
        let ts = measure(&wrapped, font_px);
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
        wrapped_labels.push(wrapped);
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

    // Edge geometry: ports on node boundaries, orthogonal routes for
    // adjacent ranks, and an outer channel for skip/back edges.
    let label_px = (font_px - 1.0).max(8.0);
    let mut node_min_x = f32::INFINITY;
    let mut node_max_x = f32::NEG_INFINITY;
    let mut node_min_y = f32::INFINITY;
    let mut node_max_y = f32::NEG_INFINITY;
    for r in &rects {
        node_min_x = node_min_x.min(r.min.x);
        node_max_x = node_max_x.max(r.max.x);
        node_min_y = node_min_y.min(r.min.y);
        node_max_y = node_max_y.max(r.max.y);
    }
    let mut edges: Vec<FlowEdgeDraw> = Vec::new();
    for (ei, e) in fc.edges.iter().enumerate() {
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
                    let wrapped = wrap_label(t, label_px, MAX_EDGE_LABEL_W, measure);
                    let sz = measure(&wrapped, label_px);
                    Some((wrapped, pos2(x + 42.0 + sz.x / 2.0, cy), sz))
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
            let d = r1.center() - r0.center();
            let len = d.length();
            if len < 0.001 || !len.is_finite() {
                continue;
            }
            let (start, tip) = edge_ports(r0, r1, vertical);
            let span = rank[e.from].abs_diff(rank[e.to]);
            let indirect = is_back.get(ei).copied().unwrap_or(false) || span > 1;
            let main_delta = if vertical {
                tip.y - start.y
            } else {
                tip.x - start.x
            };
            let raw: Vec<Pos2> = if main_delta.abs() < 0.5 {
                vec![start, tip]
            } else if !indirect {
                let cross_same = if vertical {
                    (tip.x - start.x).abs() < 0.5
                } else {
                    (tip.y - start.y).abs() < 0.5
                };
                if cross_same {
                    vec![start, tip]
                } else if vertical {
                    let mid = (start.y + tip.y) / 2.0;
                    vec![start, pos2(start.x, mid), pos2(tip.x, mid), tip]
                } else {
                    let mid = (start.x + tip.x) / 2.0;
                    vec![start, pos2(mid, start.y), pos2(mid, tip.y), tip]
                }
            } else {
                let stub = 14.0f32;
                let margin = 20.0f32;
                let sign = if main_delta > 0.0 { 1.0 } else { -1.0 };
                if vertical {
                    let mid_x = (r0.center().x + r1.center().x) / 2.0;
                    let center_x = (node_min_x + node_max_x) / 2.0;
                    let channel_x = if mid_x <= center_x {
                        node_min_x - margin
                    } else {
                        node_max_x + margin
                    };
                    let s_y = start.y + sign * stub;
                    let t_y = tip.y - sign * stub;
                    vec![
                        start,
                        pos2(start.x, s_y),
                        pos2(channel_x, s_y),
                        pos2(channel_x, t_y),
                        pos2(tip.x, t_y),
                        tip,
                    ]
                } else {
                    let mid_y = (r0.center().y + r1.center().y) / 2.0;
                    let center_y = (node_min_y + node_max_y) / 2.0;
                    let channel_y = if mid_y <= center_y {
                        node_min_y - margin
                    } else {
                        node_max_y + margin
                    };
                    let s_x = start.x + sign * stub;
                    let t_x = tip.x - sign * stub;
                    vec![
                        start,
                        pos2(s_x, start.y),
                        pos2(s_x, channel_y),
                        pos2(t_x, channel_y),
                        pos2(t_x, tip.y),
                        tip,
                    ]
                }
            };
            let pts = rounded_polyline(&raw, 10.0);
            let label = e.label.as_ref().and_then(|t| {
                if t.trim().is_empty() {
                    None
                } else {
                    let wrapped = wrap_label(t, label_px, MAX_EDGE_LABEL_W, measure);
                    let sz = measure(&wrapped, label_px);
                    Some((wrapped, point_on_polyline(&pts, 0.5), sz))
                }
            });
            edges.push(FlowEdgeDraw {
                points: pts,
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
            label: wrapped_labels[i].clone(),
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
// Sequence layout (pure)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(super) struct SeqParticipantBox {
    pub(super) rect: Rect,
    pub(super) name: String,
    pub(super) actor: bool,
}

#[derive(Debug, Clone)]
pub(super) struct SeqMessageDraw {
    pub(super) from_x: f32,
    pub(super) to_x: f32,
    pub(super) y: f32,
    pub(super) text: String,
    pub(super) text_size: Vec2,
    pub(super) label_pos: Pos2,
    pub(super) label_centered: bool,
    pub(super) dashed: bool,
    pub(super) head: SeqHead,
    pub(super) self_loop: bool,
}

#[derive(Debug, Clone)]
pub(super) struct SeqNoteDraw {
    pub(super) rect: Rect,
    pub(super) text: String,
}

#[derive(Debug, Clone)]
pub(super) struct SeqFrameDraw {
    pub(super) x0: f32,
    pub(super) x1: f32,
    pub(super) y0: f32,
    pub(super) y1: f32,
    pub(super) label: String,
    pub(super) dividers: Vec<(f32, String)>,
}

#[derive(Debug, Clone)]
pub(super) struct SeqLayout {
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) participants: Vec<SeqParticipantBox>,
    pub(super) lifelines: Vec<(f32, f32, f32)>,
    pub(super) messages: Vec<SeqMessageDraw>,
    pub(super) notes: Vec<SeqNoteDraw>,
    pub(super) frames: Vec<SeqFrameDraw>,
}

pub(super) fn layout_sequence(seq: &SequenceDiagram, font_px: f32, measure: Measure) -> SeqLayout {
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
