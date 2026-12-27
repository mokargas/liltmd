// ---------------------------------------------------------------------------
// Flowchart model and parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RankDir {
    TD,
    LR,
    RL,
    BT,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NodeShape {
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
pub(super) enum EdgeStyle {
    Solid,
    Dotted,
    Thick,
    Invisible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EdgeHead {
    None,
    Arrow,
    Circle,
    Cross,
}

#[derive(Debug, Clone)]
pub(super) struct FlowNode {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) shape: NodeShape,
}

#[derive(Debug, Clone)]
pub(super) struct FlowEdge {
    pub(super) from: usize,
    pub(super) to: usize,
    pub(super) label: Option<String>,
    pub(super) style: EdgeStyle,
    pub(super) head: EdgeHead,
}

#[derive(Debug, Clone)]
pub(super) struct Subgraph {
    pub(super) title: String,
    pub(super) members: Vec<usize>,
}

#[derive(Debug, Clone)]
pub(super) struct Flowchart {
    pub(super) nodes: Vec<FlowNode>,
    pub(super) edges: Vec<FlowEdge>,
    pub(super) subgraphs: Vec<Subgraph>,
    pub(super) dir: RankDir,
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

pub(super) fn parse_flowchart(src: &str) -> Result<Flowchart, String> {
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
// Sequence diagram model and parser
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub(super) struct SeqParticipant {
    id: String,
    pub(super) name: String,
    pub(super) actor: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SeqHead {
    Arrow,
    Open,
    Cross,
    Async,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NotePos {
    Left,
    Right,
    Over,
}

#[derive(Debug, Clone)]
pub(super) enum SeqRow {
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
pub(super) struct SequenceDiagram {
    pub(super) participants: Vec<SeqParticipant>,
    pub(super) rows: Vec<SeqRow>,
    pub(super) autonumber: bool,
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

pub(super) fn parse_sequence(src: &str) -> Result<SequenceDiagram, String> {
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
