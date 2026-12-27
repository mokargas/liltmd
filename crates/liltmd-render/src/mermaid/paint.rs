use std::cmp::Ordering;

use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Shape, Stroke,
    StrokeKind, Vec2,
};

use super::layout::{FlowLayout, SeqFrameDraw, SeqLayout, SubgraphDraw};
use super::parser::{EdgeHead, EdgeStyle, NodeShape, SeqHead};
use super::MermaidStyle;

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

// ---------------------------------------------------------------------------
// Flowchart painting
// ---------------------------------------------------------------------------

pub(super) fn paint_flow(
    p: &Painter,
    origin: Pos2,
    k: f32,
    layout: &FlowLayout,
    style: &MermaidStyle,
) {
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

    // Edge labels last so later edges and nodes never cover them.
    for e in &layout.edges {
        if let Some((text, c, sz)) = &e.label {
            let center = mp(c.x, c.y);
            let patch =
                Rect::from_center_size(center, vec2(sz.x * k + 10.0 * k, sz.y * k + 5.0 * k));
            p.rect_filled(patch, cr(3.0), style.node_fill);
            p.rect_stroke(
                patch,
                cr(3.0),
                Stroke::new((1.0 * k).max(0.5), mix(style.node_fill, style.line, 0.45)),
                StrokeKind::Inside,
            );
            p.text(
                center,
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(label_px),
                style.text,
            );
        }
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

pub(super) fn paint_sequence(
    p: &Painter,
    origin: Pos2,
    k: f32,
    layout: &SeqLayout,
    style: &MermaidStyle,
) {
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
