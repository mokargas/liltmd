use std::collections::HashSet;

use egui::{vec2, Pos2, Rect, Shape, Vec2};

use super::diagram::{
    cache_stats, classify, compute_fit, show_mermaid, DiagramKind, MAX_HEIGHT, MERMAID_CACHE_CAP,
};
use super::layout::{
    layout_flowchart, layout_sequence, MAX_EDGE_LABEL_W, MAX_NODE_TEXT_W, NODE_PAD_X, PAD,
};
use super::parser::{parse_flowchart, parse_sequence};
use super::MermaidStyle;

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

fn collect_rendered(shape: &Shape, texts: &mut Vec<(Pos2, String)>, tags: &mut Vec<String>) {
    match shape {
        Shape::Vec(children) => {
            for child in children {
                collect_rendered(child, texts, tags);
            }
        }
        Shape::Text(text) => {
            let value = text.galley.text().to_string();
            tags.push(format!("text:{value}"));
            texts.push((text.pos, value));
        }
        Shape::LineSegment { stroke, .. } => tags.push(format!("line:{:.1}", stroke.width)),
        Shape::Path(path) => tags.push(format!(
            "path:{}:{:.1}:{}",
            path.points.len(),
            path.stroke.width,
            path.closed
        )),
        Shape::Rect(rect) => tags.push(format!("rect:{:?}", rect.corner_radius)),
        Shape::Circle(_) => tags.push("circle".into()),
        Shape::Ellipse(_) => tags.push("ellipse".into()),
        _ => tags.push("other".into()),
    }
}

fn render_mermaid_in(
    ctx: &egui::Context,
    src: &str,
    max_width: f32,
    style: &MermaidStyle,
) -> (Rect, Vec<(Pos2, String)>, Vec<String>) {
    let mut rect = Rect::NOTHING;
    let mut out = ctx.run_ui(Default::default(), |ui| {
        ui.set_max_width(max_width);
        rect = show_mermaid(ui, src, style).rect;
    });
    let mut texts = Vec::new();
    let mut tags = Vec::new();
    for clipped in &out.shapes {
        collect_rendered(&clipped.shape, &mut texts, &mut tags);
    }
    out.textures_delta.clear();
    (rect, texts, tags)
}

fn render_mermaid(src: &str, max_width: f32) -> (Rect, Vec<(Pos2, String)>, Vec<String>) {
    let ctx = egui::Context::default();
    ctx.set_fonts(egui::FontDefinitions::default());
    render_mermaid_in(&ctx, src, max_width, &MermaidStyle::default())
}

fn altered_font_definitions() -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    defs.families.insert(
        egui::FontFamily::Name("liltmd-test-font".into()),
        Vec::new(),
    );
    defs
}

fn signature(src: &str) -> Vec<String> {
    render_mermaid(src, 800.0).2
}

fn has_text(texts: &[(Pos2, String)], needle: &str) -> bool {
    texts.iter().any(|(_, text)| text == needle)
}

fn text_pos(texts: &[(Pos2, String)], needle: &str) -> Pos2 {
    texts
        .iter()
        .find(|(_, text)| text == needle)
        .unwrap_or_else(|| panic!("missing rendered text {needle:?} in {texts:?}"))
        .0
}

#[test]
fn flowchart_renders_nodes_and_shapes() {
    let src = "flowchart TD\n A[Rect] --> B(Round) --> C([Stadium])\n D[[Sub]] --> E[(Cyl)] --> F((Circle))\n G{Diamond} --> H{{Hex}} --> I>Flag]\n J[\"quoted (label)\"]";
    let (_, texts, _) = render_mermaid(src, 900.0);
    for label in [
        "Rect",
        "Round",
        "Stadium",
        "Sub",
        "Cyl",
        "Circle",
        "Diamond",
        "Hex",
        "Flag",
        "quoted (label)",
    ] {
        assert!(has_text(&texts, label), "missing node label {label:?}");
    }
    assert!(!texts.iter().any(|(_, text)| text.contains("-->")));

    let shapes = [
        ("rect", "A[L]"),
        ("round", "A(L)"),
        ("stadium", "A([L])"),
        ("subroutine", "A[[L]]"),
        ("cylinder", "A[(L)]"),
        ("circle", "A((L))"),
        ("diamond", "A{L}"),
        ("hexagon", "A{{L}}"),
        ("asymmetric", "A>L]"),
    ];
    let mut distinct = HashSet::new();
    for (name, decl) in shapes {
        let src = format!("flowchart TD\n {decl}");
        let (_, texts, tags) = render_mermaid(&src, 300.0);
        assert!(has_text(&texts, "L"), "shape {name} lost its label");
        assert!(
            distinct.insert(tags.join("|")),
            "shape {name} painted identically to another shape"
        );
    }
    assert_eq!(distinct.len(), shapes.len());
}

#[test]
fn flowchart_renders_edges_labels_and_groups() {
    let src = "graph LR\n A & B --> C\n C -->|yes| D\n D -- maybe --> E\n E -. dotted .-> F\n F ==> G\n G ---> H\n H --- I\n A ~~~ H\n A --o B\n A --x C";
    let (_, texts, _) = render_mermaid(src, 1200.0);
    for label in ["yes", "maybe", "dotted"] {
        assert!(has_text(&texts, label), "missing edge label {label:?}");
    }
    let a = text_pos(&texts, "A");
    let b = text_pos(&texts, "B");
    let c = text_pos(&texts, "C");
    assert!((a.y - b.y).abs() < 0.5, "grouped nodes should share a rank");
    assert!(b.x > a.x + 1.0, "grouped nodes should be distinct");
    assert!(c.x > a.x + 1.0, "LR edge should place target to the right");

    let count_edges = |tags: &[String]| {
        tags.iter()
            .filter(|tag| tag.starts_with("line:") || tag.starts_with("path:"))
            .count()
    };
    let grouped = render_mermaid("graph LR\n A & B --> C", 800.0).2;
    let single = render_mermaid("graph LR\n A --> C", 800.0).2;
    assert!(
        count_edges(&grouped) > count_edges(&single),
        "A & B group did not produce two edges"
    );

    let base = signature("flowchart TD\n A --> B");
    for (name, src) in [
        ("dotted", "flowchart TD\n A -.-> B"),
        ("thick", "flowchart TD\n A ==> B"),
        ("invisible", "flowchart TD\n A ~~~ B"),
        ("none", "flowchart TD\n A --- B"),
        ("circle", "flowchart TD\n A --o B"),
        ("cross", "flowchart TD\n A --x B"),
    ] {
        assert_ne!(
            signature(src),
            base,
            "edge style {name} painted like solid arrow"
        );
    }
    assert!(
        signature("flowchart TD\n A ~~~ B").len() < base.len(),
        "invisible edge should paint fewer shapes than a solid edge"
    );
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
fn flowchart_renders_subgraphs_and_ignores_unsupported_statements() {
    let src = "flowchart TD\n subgraph Group [My Group]\n  A --> B\n  subgraph inner\n   B --> C\n  end\n end\n C --> D\n classDef bad fill:#f00\n class A bad\n style B fill:#00f\n linkStyle 0 stroke:#f00\n click A \"http://x\"\n direction LR";
    let (_, texts, _) = render_mermaid(src, 900.0);
    for label in ["A", "B", "C", "D", "My Group", "inner"] {
        assert!(has_text(&texts, label), "missing rendered label {label:?}");
    }
    assert!(!texts.iter().any(|(_, text)| text.contains("http://x")));
    assert!(!texts.iter().any(|(_, text)| text.contains("fill:#f00")));

    let just_title = render_mermaid("graph TD\nsubgraph JustTitle\n A --> B\nend", 600.0);
    assert!(has_text(&just_title.1, "JustTitle"));

    let lonely = render_mermaid("flowchart LR\nsubgraph lonely\nend\nA-->B", 600.0);
    let plain = render_mermaid("flowchart LR\nA-->B", 600.0);
    assert_eq!(lonely.2, plain.2, "empty subgraph should not be painted");
    assert!(!has_text(&lonely.1, "lonely"));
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
fn long_node_labels_wrap_inside_nodes() {
    let long = "This is a very long node label that should wrap onto several lines instead of stretching the diagram";
    let token = "supercalifragilisticexpialidocioussupercalifragilisticexpialidocious";
    let src = format!("flowchart TD\n A[{long}] --> B[{token}]");
    let fc = parse_flowchart(&src).unwrap();
    let layout = layout_flowchart(&fc, 14.0, &mock_measure);
    let a = layout
        .nodes
        .iter()
        .find(|n| n.label.contains("very long"))
        .unwrap();
    assert!(a.label.contains('\n'));
    for line in a.label.lines() {
        assert!(
            mock_measure(line, 14.0).x <= MAX_NODE_TEXT_W + 0.01,
            "wrapped line too wide: {line}"
        );
    }
    let unwrapped = mock_measure(long, 14.0).x;
    assert!(a.rect.width() <= MAX_NODE_TEXT_W + 2.0 * NODE_PAD_X + 0.01);
    assert!(a.rect.width() < unwrapped + 2.0 * NODE_PAD_X);
    let b = layout
        .nodes
        .iter()
        .find(|n| n.label.contains("supercali"))
        .unwrap();
    assert!(b.label.lines().count() > 1);
    for line in b.label.lines() {
        assert!(mock_measure(line, 14.0).x <= MAX_NODE_TEXT_W + 0.01);
    }
    let fc2 = parse_flowchart("flowchart TD\n A[One<br/>Two] --> B[Short]").unwrap();
    let l2 = layout_flowchart(&fc2, 14.0, &mock_measure);
    assert!(l2.nodes.iter().any(|n| n.label == "One\nTwo"));
}

#[test]
fn skip_and_back_edges_route_outside_nodes() {
    for (dir, vertical) in [("TD", true), ("LR", false)] {
        let src =
            format!("flowchart {dir}\n A[Start] --> C[Finish]\n A --> B[Middle] --> C\n C --> A");
        let fc = parse_flowchart(&src).unwrap();
        let layout = layout_flowchart(&fc, 14.0, &mock_measure);
        assert_eq!(layout.edges.len(), 4);
        let min_x = layout
            .nodes
            .iter()
            .map(|n| n.rect.min.x)
            .fold(f32::INFINITY, f32::min);
        let max_x = layout
            .nodes
            .iter()
            .map(|n| n.rect.max.x)
            .fold(f32::NEG_INFINITY, f32::max);
        let min_y = layout
            .nodes
            .iter()
            .map(|n| n.rect.min.y)
            .fold(f32::INFINITY, f32::min);
        let max_y = layout
            .nodes
            .iter()
            .map(|n| n.rect.max.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let middle = layout.nodes.iter().find(|n| n.label == "Middle").unwrap();
        for e in &layout.edges {
            assert!(e.points.len() >= 2);
            for p in &e.points {
                assert!(p.x.is_finite() && p.y.is_finite());
                assert!(
                    p.x >= 0.0 && p.y >= 0.0,
                    "{dir}: edge point outside non-negative bounds: {p:?}"
                );
                assert!(
                    !middle.rect.shrink(0.5).contains(*p),
                    "{dir}: edge point inside middle node: {p:?}"
                );
            }
        }
        let id = |name: &str| fc.nodes.iter().position(|n| n.id == name).unwrap();
        for (from, to) in [("A", "C"), ("C", "A")] {
            let idx = fc
                .edges
                .iter()
                .position(|e| e.from == id(from) && e.to == id(to))
                .unwrap();
            let draw = &layout.edges[idx];
            let outside = draw.points.iter().any(|p| {
                if vertical {
                    p.x < min_x || p.x > max_x
                } else {
                    p.y < min_y || p.y > max_y
                }
            });
            assert!(outside, "{dir}: {from}->{to} did not use an outer channel");
        }
    }
}

#[test]
fn edge_labels_wrap_and_sit_on_route() {
    let long = "a very long edge label that should wrap instead of covering both nodes";
    let src = format!("flowchart TD\n A[One] -->|{long}| B[Two]");
    let fc = parse_flowchart(&src).unwrap();
    let layout = layout_flowchart(&fc, 14.0, &mock_measure);
    let e = &layout.edges[0];
    let (text, pos, sz) = e.label.as_ref().unwrap();
    assert!(text.contains('\n'));
    for line in text.lines() {
        assert!(mock_measure(line, 13.0).x <= MAX_EDGE_LABEL_W + 0.01);
    }
    assert!(pos.x.is_finite() && pos.y.is_finite());
    assert!(sz.x <= MAX_EDGE_LABEL_W + 0.01);
    for n in &layout.nodes {
        assert!(!n.rect.contains(*pos), "label center inside a node");
    }
    let fc2 = parse_flowchart("flowchart TD\n A[One] --> B[Two]").unwrap();
    let l2 = layout_flowchart(&fc2, 14.0, &mock_measure);
    let e2 = &l2.edges[0];
    assert_eq!(e2.points.len(), 2);
    assert!((e2.points[0].x - e2.points[1].x).abs() < 0.01);
    assert!(e2.points[0].y < e2.points[1].y);
}

#[test]
fn sequence_renders_participants_messages_notes_blocks() {
    let src = "sequenceDiagram\n autonumber\n participant A as Alice\n actor B as Bob\n A->>B: Hello\n B-->>A: Hi there\n A->B: open\n B-->A: open dashed\n A-xB: cross\n A--xB: cross dashed\n A-)B: async\n A--)B: async dashed\n Note left of A: left note\n Note right of B: right note\n Note over A: over one\n Note over A,B: over two\n loop Every minute\n  A->>B: ping\n  alt ok\n   B->>A: pong\n  else fail\n   B->>A: timeout\n  end\n end\n opt maybe\n  A->>B: extra\n end";
    let (_, texts, _) = render_mermaid(src, 1200.0);
    for label in [
        "Alice",
        "Bob",
        "1. Hello",
        "2. Hi there",
        "3. open",
        "4. open dashed",
        "5. cross",
        "6. cross dashed",
        "7. async",
        "8. async dashed",
        "left note",
        "right note",
        "over one",
        "over two",
        "loop Every minute",
        "alt ok",
        "else fail",
        "opt maybe",
        "12. extra",
    ] {
        assert!(
            has_text(&texts, label),
            "missing rendered sequence text {label:?}"
        );
    }

    let simple = "sequenceDiagram\n X->>Y: hi\n Y->>X: yo\n Note over X,Y: n";
    let (_, simple_texts, _) = render_mermaid(simple, 600.0);
    for label in ["X", "Y", "hi", "yo", "n"] {
        assert!(
            has_text(&simple_texts, label),
            "missing sequence text {label:?}"
        );
    }
    assert!(!simple_texts.iter().any(|(_, text)| text.starts_with("1.")));

    let arrow = signature("sequenceDiagram\n A->>B: m");
    assert_ne!(
        signature("sequenceDiagram\n A-->>B: m"),
        arrow,
        "dashed message painted like solid"
    );
    assert_ne!(
        signature("sequenceDiagram\n A-xB: m"),
        arrow,
        "cross head painted like arrow"
    );
    assert_ne!(
        signature("sequenceDiagram\n A-)B: m"),
        arrow,
        "open head painted like arrow"
    );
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
fn all_render_paths_and_arbitrary_inputs_never_panic() {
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
    let explicit = [
        ("empty", ""),
        ("whitespace", "   \n\t\n"),
        (
            "unsupported",
            "pie title Pets\n \"Dogs\": 40\n \"Cats\": 60",
        ),
        (
            "flowchart",
            "flowchart TD\n A[One] -->|go| B{Two}\n B --> C([Three])\n subgraph G\n  A --> C\n end\n C --> C",
        ),
        (
            "sequence",
            "sequenceDiagram\n autonumber\n actor A as Alice\n participant B as Bob\n A->>B: Hello\n Note over A,B: note\n loop retry\n  B-->>A: ok\n else no\n  B->>B: self\n end\n Note left of A: left\n Note right of B: right",
        ),
        ("parse_error", "flowchart TD\n subgraph nothing\n end"),
    ];
    for (name, src) in explicit {
        let _ = classify(src);
        let _ = parse_flowchart(src);
        let _ = parse_sequence(src);
        let (_, _, tags) = render_mermaid(src, 800.0);
        assert!(!tags.is_empty(), "{name} painted nothing");
    }
    for src in &corpus {
        let _ = classify(src);
        let _ = parse_flowchart(src);
        let _ = parse_sequence(src);
    }
    egui::__run_test_ui(|ui| {
        let style = MermaidStyle::default();
        for src in explicit
            .iter()
            .map(|(_, src)| *src)
            .chain(corpus.iter().take(60).map(String::as_str))
        {
            let r = show_mermaid(ui, src, &style);
            assert!(r.rect.width().is_finite() && r.rect.height().is_finite());
            assert!(
                r.rect.width() > 0.0 && r.rect.height() > 0.0,
                "empty allocation for {src:?}"
            );
        }
    });
}

#[test]
fn mermaid_cache_reuses_and_invalidates() {
    let ctx = egui::Context::default();
    ctx.set_fonts(egui::FontDefinitions::default());
    let style = MermaidStyle::default();
    let src = "flowchart TD\n A[Alpha] --> B[Beta]\n";

    let (rect_a, texts_a, tags_a) = render_mermaid_in(&ctx, src, 800.0, &style);
    let stats = cache_stats(&ctx);
    assert_eq!(
        (stats.hits, stats.misses, stats.flow_len, stats.sequence_len),
        (0, 1, 1, 0)
    );

    let (rect_b, texts_b, tags_b) = render_mermaid_in(&ctx, src, 800.0, &style);
    let stats = cache_stats(&ctx);
    assert_eq!(
        (stats.hits, stats.misses, stats.flow_len, stats.sequence_len),
        (1, 1, 1, 0)
    );
    assert_eq!(rect_a, rect_b);
    assert_eq!(texts_a, texts_b);
    assert_eq!(tags_a, tags_b);

    let seq_src = "sequenceDiagram\n participant A\n participant B\n A->>B: Hello\n";
    let _ = render_mermaid_in(&ctx, seq_src, 800.0, &style);
    let _ = render_mermaid_in(&ctx, seq_src, 800.0, &style);
    let stats = cache_stats(&ctx);
    assert_eq!(
        (stats.hits, stats.misses, stats.flow_len, stats.sequence_len),
        (2, 2, 1, 1)
    );

    let other = "flowchart TD\n A[One] --> C[Three]\n";
    let _ = render_mermaid_in(&ctx, other, 800.0, &style);
    let stats = cache_stats(&ctx);
    assert_eq!(
        (stats.hits, stats.misses, stats.flow_len, stats.sequence_len),
        (2, 3, 2, 1)
    );

    let mut bigger = style;
    bigger.font_px += 6.0;
    let _ = render_mermaid_in(&ctx, src, 800.0, &bigger);
    let stats = cache_stats(&ctx);
    assert_eq!(
        (stats.hits, stats.misses, stats.flow_len, stats.sequence_len),
        (2, 4, 3, 1)
    );

    // Replacing fonts clears cached geometry and paints fresh galleys.
    ctx.set_fonts(altered_font_definitions());
    let (rect_changed, texts_changed, _) = render_mermaid_in(&ctx, src, 800.0, &style);
    let stats = cache_stats(&ctx);
    assert_eq!(
        (stats.hits, stats.misses, stats.flow_len, stats.sequence_len),
        (2, 5, 1, 0)
    );
    assert!(rect_changed.width() > 0.0 && rect_changed.height() > 0.0);
    assert!(has_text(&texts_changed, "Alpha"));

    let _ = render_mermaid_in(&ctx, src, 800.0, &style);
    let stats = cache_stats(&ctx);
    assert_eq!(
        (stats.hits, stats.misses, stats.flow_len, stats.sequence_len),
        (3, 5, 1, 0)
    );
}

#[test]
fn mermaid_cache_is_bounded() {
    let ctx = egui::Context::default();
    ctx.set_fonts(egui::FontDefinitions::default());
    let style = MermaidStyle::default();
    let total = MERMAID_CACHE_CAP + 5;
    for i in 0..total {
        let src = format!("flowchart TD\n A{i}[Node{i}] --> B{i}[Next{i}]\n");
        let _ = render_mermaid_in(&ctx, &src, 800.0, &style);
    }
    let stats = cache_stats(&ctx);
    assert_eq!(stats.hits, 0);
    assert_eq!(stats.misses, total);
    assert_eq!(stats.flow_len, MERMAID_CACHE_CAP);
    assert_eq!(stats.sequence_len, 0);
}

#[test]
fn render_scales_to_available_width() {
    let src =
        "flowchart LR\n A[Alpha] --> B[Beta] --> C[Gamma] --> D[Delta] --> E[Epsilon]\n A --> E";
    let (full, _, _) = render_mermaid(src, 4000.0);
    let (narrow, _, _) = render_mermaid(src, 160.0);
    assert!(narrow.width() > 0.0 && narrow.width() <= 161.0);
    assert!(
        narrow.width() < full.width() * 0.8,
        "diagram did not shrink to the available width: full={full:?} narrow={narrow:?}"
    );
    assert!(
        narrow.height() > 0.0 && narrow.height() < full.height(),
        "diagram height did not scale with fit width: full={full:?} narrow={narrow:?}"
    );
}
