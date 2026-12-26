//! Native LaTeX math renderer for egui.
//!
//! Parses a practical subset of LaTeX into a small box model and paints it
//! with the egui painter (text galleys plus vector rules, radicals, scalable
//! delimiters and accents). No web views and no extra dependencies.

use std::sync::Arc;

use egui::{Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

/// Visual parameters for math rendering.
#[derive(Debug, Clone, Copy)]
pub struct MathStyle {
    pub color: Color32,
    pub font_px: f32,
}

impl Default for MathStyle {
    fn default() -> Self {
        Self {
            color: Color32::from_gray(220),
            font_px: 18.0,
        }
    }
}

// ---------------------------------------------------------------------------
// AST
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Row(Vec<Node>),
    Text(String, TextKind),
    Frac(Box<Node>, Box<Node>),
    Scripts {
        base: Box<Node>,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
    },
    Sqrt {
        index: Option<Box<Node>>,
        body: Box<Node>,
    },
    Delim {
        left: String,
        right: String,
        body: Box<Node>,
    },
    BigOp {
        symbol: String,
        limits: bool,
        sup: Option<Box<Node>>,
        sub: Option<Box<Node>>,
    },
    Space(f32),
    Accent {
        kind: AccentKind,
        body: Box<Node>,
    },
    Matrix {
        env: String,
        rows: Vec<Vec<Node>>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextKind {
    /// Single italic-style variables (rendered upright with the text font).
    Variable,
    /// Numbers, operators and function names.
    Upright,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccentKind {
    Hat,
    Bar,
    Vec,
    Tilde,
    Dot,
    Overline,
}

fn command_text(cmd: &str) -> Option<(&'static str, bool)> {
    // (glyph, italic)
    Some(match cmd {
        "alpha" => ("α", true),
        "beta" => ("β", true),
        "gamma" => ("γ", true),
        "delta" => ("δ", true),
        "epsilon" | "varepsilon" => ("ε", true),
        "zeta" => ("ζ", true),
        "eta" => ("η", true),
        "theta" => ("θ", true),
        "vartheta" => ("ϑ", true),
        "iota" => ("ι", true),
        "kappa" => ("κ", true),
        "lambda" => ("λ", true),
        "mu" => ("μ", true),
        "nu" => ("ν", true),
        "xi" => ("ξ", true),
        "pi" | "varpi" => ("π", true),
        "rho" | "varrho" => ("ρ", true),
        "sigma" => ("σ", true),
        "varsigma" => ("ς", true),
        "tau" => ("τ", true),
        "upsilon" => ("υ", true),
        "phi" | "varphi" => ("φ", true),
        "chi" => ("χ", true),
        "psi" => ("ψ", true),
        "omega" => ("ω", true),
        "Gamma" => ("Γ", false),
        "Delta" => ("Δ", false),
        "Theta" => ("Θ", false),
        "Lambda" => ("Λ", false),
        "Xi" => ("Ξ", false),
        "Pi" => ("Π", false),
        "Sigma" => ("Σ", false),
        "Upsilon" => ("Υ", false),
        "Phi" => ("Φ", false),
        "Psi" => ("Ψ", false),
        "Omega" => ("Ω", false),
        "times" => ("×", false),
        "cdot" => ("·", false),
        "div" => ("÷", false),
        "pm" => ("±", false),
        "mp" => ("∓", false),
        "le" | "leq" => ("≤", false),
        "ge" | "geq" => ("≥", false),
        "ne" | "neq" => ("≠", false),
        "approx" => ("≈", false),
        "equiv" => ("≡", false),
        "sim" => ("∼", false),
        "simeq" => ("≃", false),
        "cong" => ("≅", false),
        "propto" => ("∝", false),
        "in" => ("∈", false),
        "notin" => ("∉", false),
        "subset" => ("⊂", false),
        "subseteq" => ("⊆", false),
        "supset" => ("⊃", false),
        "supseteq" => ("⊇", false),
        "cup" => ("∪", false),
        "cap" => ("∩", false),
        "forall" => ("∀", false),
        "exists" => ("∃", false),
        "nexists" => ("∄", false),
        "to" | "rightarrow" => ("→", false),
        "leftarrow" => ("←", false),
        "leftrightarrow" => ("↔", false),
        "Rightarrow" => ("⇒", false),
        "Leftarrow" => ("⇐", false),
        "Leftrightarrow" => ("⇔", false),
        "mapsto" => ("↦", false),
        "longmapsto" => ("⟼", false),
        "infty" => ("∞", false),
        "partial" => ("∂", false),
        "nabla" => ("∇", false),
        "emptyset" | "varnothing" => ("∅", false),
        "ldots" | "dots" => ("…", false),
        "cdots" => ("⋯", false),
        "vdots" => ("⋮", false),
        "ddots" => ("⋱", false),
        "prime" => ("′", false),
        "angle" => ("∠", false),
        "perp" => ("⊥", false),
        "parallel" => ("∥", false),
        "deg" => ("°", false),
        "circ" => ("∘", false),
        "ast" => ("∗", false),
        "star" => ("⋆", false),
        "oplus" => ("⊕", false),
        "otimes" => ("⊗", false),
        "odot" => ("⊙", false),
        "neg" | "lnot" => ("¬", false),
        "land" | "wedge" => ("∧", false),
        "lor" | "vee" => ("∨", false),
        "mid" => ("|", false),
        "nmid" => ("∤", false),
        "ll" => ("≪", false),
        "gg" => ("≫", false),
        "prec" => ("≺", false),
        "succ" => ("≻", false),
        "therefore" => ("∴", false),
        "because" => ("∵", false),
        "hbar" => ("ℏ", false),
        "ell" => ("ℓ", false),
        "Re" => ("ℜ", false),
        "Im" => ("ℑ", false),
        "aleph" => ("ℵ", false),
        "sin" | "cos" | "tan" | "cot" | "sec" | "csc" | "arcsin" | "arccos" | "arctan" => {
            return Some((Box::leak(cmd.to_string().into_boxed_str()), false));
        }
        "sinh" | "cosh" | "tanh" | "log" | "ln" | "exp" | "lim" | "max" | "min" | "det" | "gcd"
        | "sup" | "inf" | "arg" | "dim" | "ker" | "Pr" => {
            return Some((Box::leak(cmd.to_string().into_boxed_str()), false));
        }
        "quad" => ("\u{2003}", false),
        "qquad" => ("\u{2003}\u{2003}", false),
        "," | ";" | ":" | " " | "!" => (" ", false),
        _ => return None,
    })
}

fn big_op(cmd: &str) -> Option<(&'static str, bool)> {
    // (symbol, limits_by_default)
    Some(match cmd {
        "sum" => ("∑", true),
        "prod" => ("∏", true),
        "coprod" => ("∐", true),
        "int" => ("∫", false),
        "iint" => ("∬", false),
        "iiint" => ("∭", false),
        "oint" => ("∮", false),
        "bigcup" => ("⋃", true),
        "bigcap" => ("⋂", true),
        "bigoplus" => ("⨁", true),
        "bigotimes" => ("⨂", true),
        _ => return None,
    })
}

fn accent_kind(cmd: &str) -> Option<AccentKind> {
    Some(match cmd {
        "hat" | "widehat" => AccentKind::Hat,
        "bar" => AccentKind::Bar,
        "vec" | "overrightarrow" => AccentKind::Vec,
        "tilde" | "widetilde" => AccentKind::Tilde,
        "dot" => AccentKind::Dot,
        "overline" => AccentKind::Overline,
        _ => return None,
    })
}

fn delimiter_glyph(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "(" | ")" | "[" | "]" | "|" | "." => Box::leak(cmd.to_string().into_boxed_str()),
        "\\{" | "\\}" => {
            if cmd == "\\{" {
                "{"
            } else {
                "}"
            }
        }
        "langle" => "⟨",
        "rangle" => "⟩",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "vert" => "|",
        "Vert" => "‖",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/// Maximum nesting depth for groups, fractions, scripts and delimiters.
/// Deeper input is consumed without recursing so hostile or accidental input
/// (thousands of nested braces or \left( … ) cannot overflow the stack.
const MAX_DEPTH: usize = 64;

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    src: &'a str,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn new(src: &'a str) -> Self {
        Self {
            chars: src.chars().collect(),
            pos: 0,
            src,
            depth: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        Some(c)
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c.is_whitespace() {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    /// Read a `\command` name (without the backslash). A single non-letter
    /// character counts as its own command (e.g. `\,`, `\{`).
    fn read_command(&mut self) -> String {
        let mut name = String::new();
        match self.peek() {
            Some(c) if c.is_ascii_alphabetic() => {
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphabetic() || c == '*' {
                        name.push(c);
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                name
            }
            Some(c) => {
                self.pos += 1;
                name.push(c);
                name
            }
            None => name,
        }
    }

    fn parse_sequence(&mut self, stop_at_right: bool) -> Vec<Node> {
        if self.depth >= MAX_DEPTH {
            // Too deep: do not recurse; the caller's loop keeps consuming the
            // remaining tokens one at a time.
            return Vec::new();
        }
        self.depth += 1;
        let nodes = self.parse_sequence_inner(stop_at_right);
        self.depth -= 1;
        nodes
    }

    fn parse_sequence_inner(&mut self, stop_at_right: bool) -> Vec<Node> {
        let mut nodes = Vec::new();
        loop {
            self.skip_ws();
            let Some(c) = self.peek() else { break };
            if c == '}' {
                break;
            }
            if stop_at_right && c == '\\' {
                // Peek ahead for \right or \end.
                let save = self.pos;
                self.pos += 1;
                let cmd = self.read_command();
                self.pos = save;
                if cmd == "right" || cmd == "end" {
                    break;
                }
            }
            if c == '&' {
                // Outside a matrix, treat & as a space.
                self.pos += 1;
                nodes.push(Node::Space(0.5));
                continue;
            }
            if c == '\\' && self.chars.get(self.pos + 1) == Some(&'\\') {
                // Line break outside a matrix: ignore.
                self.pos += 2;
                continue;
            }
            let atom = self.parse_atom();
            let atom = self.parse_scripts(atom);
            nodes.push(atom);
        }
        nodes
    }

    fn parse_group(&mut self) -> Node {
        self.skip_ws();
        if self.depth >= MAX_DEPTH {
            if self.peek() == Some('{') {
                self.pos += 1;
            }
            return Node::Row(Vec::new());
        }
        self.depth += 1;
        let node = self.parse_group_inner();
        self.depth -= 1;
        node
    }

    fn parse_group_inner(&mut self) -> Node {
        self.skip_ws();
        if self.peek() == Some('{') {
            self.pos += 1;
            let seq = self.parse_sequence(false);
            if self.peek() == Some('}') {
                self.pos += 1;
            }
            Node::Row(seq)
        } else if self.peek() == Some('\\') {
            self.pos += 1;
            let cmd = self.read_command();
            self.command_node(&cmd)
        } else if let Some(c) = self.next() {
            self.char_node(c)
        } else {
            Node::Row(Vec::new())
        }
    }

    fn parse_scripts(&mut self, mut base: Node) -> Node {
        let mut sup: Option<Box<Node>> = None;
        let mut sub: Option<Box<Node>> = None;
        loop {
            match self.peek() {
                Some('^') => {
                    self.pos += 1;
                    let s = self.parse_group();
                    sup = Some(Box::new(s));
                }
                Some('_') => {
                    self.pos += 1;
                    let s = self.parse_group();
                    sub = Some(Box::new(s));
                }
                _ => break,
            }
        }
        if let Node::BigOp {
            symbol,
            limits,
            sup: prev_sup,
            sub: prev_sub,
        } = base
        {
            return Node::BigOp {
                symbol,
                limits,
                sup: sup.or(prev_sup),
                sub: sub.or(prev_sub),
            };
        }
        if sup.is_none() && sub.is_none() {
            return base;
        }
        base = Node::Scripts {
            base: Box::new(base),
            sup,
            sub,
        };
        base
    }

    fn char_node(&self, c: char) -> Node {
        match c {
            '{' | '}' => Node::Row(Vec::new()),
            '&' => Node::Space(0.5),
            '~' => Node::Space(0.3),
            '-' => Node::Text("−".into(), TextKind::Upright),
            '*' => Node::Text("∗".into(), TextKind::Upright),
            '\'' => Node::Text("′".into(), TextKind::Upright),
            c if c.is_alphabetic() => Node::Text(c.to_string(), TextKind::Variable),
            c => Node::Text(c.to_string(), TextKind::Upright),
        }
    }

    fn command_node(&mut self, cmd: &str) -> Node {
        match cmd {
            "frac" | "dfrac" | "tfrac" => {
                let num = self.parse_group();
                let den = self.parse_group();
                Node::Frac(Box::new(num), Box::new(den))
            }
            "binom" => {
                let n = self.parse_group();
                let k = self.parse_group();
                Node::Delim {
                    left: "(".into(),
                    right: ")".into(),
                    body: Box::new(Node::Row(vec![Node::Frac(Box::new(n), Box::new(k))])),
                }
            }
            "sqrt" => {
                self.skip_ws();
                let index = if self.peek() == Some('[') {
                    self.pos += 1;
                    let mut depth = 0;
                    let start = self.pos;
                    while let Some(c) = self.peek() {
                        if c == '[' {
                            depth += 1;
                        } else if c == ']' {
                            if depth == 0 {
                                break;
                            }
                            depth -= 1;
                        }
                        self.pos += 1;
                    }
                    let idx_src: String = self.chars[start..self.pos].iter().collect();
                    if self.peek() == Some(']') {
                        self.pos += 1;
                    }
                    let mut sub_parser = Parser::new(&idx_src);
                    Some(Box::new(Node::Row(sub_parser.parse_sequence(false))))
                } else {
                    None
                };
                let body = self.parse_group();
                Node::Sqrt {
                    index,
                    body: Box::new(body),
                }
            }
            "left" => {
                self.skip_ws();
                let left = self.read_delimiter();
                let body = Node::Row(self.parse_sequence(true));
                // Consume \right <delim>
                self.skip_ws();
                let mut right = String::new();
                if self.peek() == Some('\\') {
                    let save = self.pos;
                    self.pos += 1;
                    let c = self.read_command();
                    if c == "right" {
                        self.skip_ws();
                        right = self.read_delimiter();
                    } else {
                        self.pos = save;
                    }
                }
                Node::Delim {
                    left,
                    right,
                    body: Box::new(body),
                }
            }
            "right" => {
                // Stray \right: ignore the delimiter.
                self.skip_ws();
                let _ = self.read_delimiter();
                Node::Row(Vec::new())
            }
            "begin" => {
                self.skip_ws();
                let env = self.read_raw_braced();
                let mut rows: Vec<Vec<Node>> = Vec::new();
                let mut row: Vec<Node> = Vec::new();
                loop {
                    self.skip_ws();
                    let Some(c) = self.peek() else { break };
                    if c == '}' {
                        break;
                    }
                    if c == '\\' {
                        let save = self.pos;
                        self.pos += 1;
                        let next_cmd = self.read_command();
                        if next_cmd == "end" {
                            self.skip_ws();
                            let _ = self.read_raw_braced();
                            break;
                        } else if next_cmd == "\\" {
                            rows.push(std::mem::take(&mut row));
                            continue;
                        } else {
                            self.pos = save;
                        }
                    }
                    if c == '&' {
                        self.pos += 1;
                        row.push(Node::Space(0.0));
                        continue;
                    }
                    let atom = self.parse_atom();
                    let atom = self.parse_scripts(atom);
                    row.push(atom);
                }
                if !row.is_empty() || rows.is_empty() {
                    rows.push(row);
                }
                // Split cells on the marker Space(0.0).
                let rows = rows
                    .into_iter()
                    .map(|r| {
                        let mut cells: Vec<Vec<Node>> = vec![Vec::new()];
                        for n in r {
                            if matches!(n, Node::Space(0.0)) {
                                cells.push(Vec::new());
                            } else {
                                cells.last_mut().unwrap().push(n);
                            }
                        }
                        cells.into_iter().map(Node::Row).collect()
                    })
                    .collect();
                Node::Matrix { env, rows }
            }
            "end" => {
                self.skip_ws();
                let _ = self.read_raw_braced();
                Node::Row(Vec::new())
            }
            "text" | "mathrm" | "operatorname" | "textrm" | "textbf" => {
                let raw = self.read_raw_braced();
                Node::Text(raw, TextKind::Upright)
            }
            "mathbf" | "boldsymbol" | "bm" | "mathit" | "mathcal" | "mathbb" | "mathsf"
            | "mathtt" => {
                let raw = self.read_raw_braced();
                let mapped = if cmd == "mathbb" {
                    raw.chars()
                        .map(|c| match c {
                            'R' => 'ℝ',
                            'N' => 'ℕ',
                            'Z' => 'ℤ',
                            'Q' => 'ℚ',
                            'C' => 'ℂ',
                            'P' => 'ℙ',
                            other => other,
                        })
                        .collect()
                } else {
                    raw
                };
                Node::Text(mapped, TextKind::Upright)
            }
            "displaystyle" | "textstyle" | "limits" | "nolimits" => Node::Row(Vec::new()),
            "\\" => Node::Space(0.0),
            "{" => Node::Text("{".into(), TextKind::Upright),
            "}" => Node::Text("}".into(), TextKind::Upright),
            "%" | "$" | "&" | "#" | "_" => Node::Text(cmd.to_string(), TextKind::Upright),
            "," | ";" | ":" | "!" | " " => Node::Space(0.17),
            "quad" => Node::Space(1.0),
            "qquad" => Node::Space(2.0),
            other => {
                if let Some((sym, _)) = big_op(other) {
                    return Node::BigOp {
                        symbol: sym.to_string(),
                        limits: true,
                        sup: None,
                        sub: None,
                    };
                }
                if let Some(kind) = accent_kind(other) {
                    let body = self.parse_group();
                    return Node::Accent {
                        kind,
                        body: Box::new(body),
                    };
                }
                if let Some((text, _)) = command_text(other) {
                    let kind = if other == "quad" || other == "qquad" {
                        TextKind::Upright
                    } else if text.chars().count() == 1
                        && text.chars().all(|c| c.is_alphabetic())
                        && !matches!(
                            other,
                            "Gamma"
                                | "Delta"
                                | "Theta"
                                | "Lambda"
                                | "Xi"
                                | "Pi"
                                | "Sigma"
                                | "Upsilon"
                                | "Phi"
                                | "Psi"
                                | "Omega"
                                | "hbar"
                                | "ell"
                                | "aleph"
                        )
                    {
                        TextKind::Variable
                    } else {
                        TextKind::Upright
                    };
                    return Node::Text(text.to_string(), kind);
                }
                // Unknown command: render its name upright rather than fail.
                Node::Text(format!("\\{other}"), TextKind::Upright)
            }
        }
    }

    fn read_delimiter(&mut self) -> String {
        self.skip_ws();
        match self.peek() {
            Some('\\') => {
                self.pos += 1;
                let cmd = self.read_command();
                delimiter_glyph(&cmd).unwrap_or("").to_string()
            }
            Some(c) => {
                self.pos += 1;
                if c == '.' {
                    String::new()
                } else {
                    c.to_string()
                }
            }
            None => String::new(),
        }
    }

    fn read_raw_braced(&mut self) -> String {
        self.skip_ws();
        if self.peek() != Some('{') {
            return String::new();
        }
        self.pos += 1;
        let mut depth = 1usize;
        let mut out = String::new();
        while let Some(c) = self.next() {
            match c {
                '{' => {
                    depth += 1;
                    out.push(c);
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                _ => out.push(c),
            }
        }
        out
    }

    fn parse_atom(&mut self) -> Node {
        self.skip_ws();
        match self.peek() {
            Some('{') => self.parse_group(),
            Some('\\') => {
                self.pos += 1;
                let cmd = self.read_command();
                if cmd == "\\" {
                    return Node::Space(0.0);
                }
                self.command_node(&cmd)
            }
            Some(c) => {
                self.pos += 1;
                self.char_node(c)
            }
            None => Node::Row(Vec::new()),
        }
    }
}

fn parse_latex(src: &str) -> Node {
    let mut parser = Parser::new(src);
    let nodes = parser.parse_sequence(false);
    let _ = parser.src;
    Node::Row(nodes)
}

// ---------------------------------------------------------------------------
// Layout
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum Draw {
    Group(Vec<(f32, Draw)>),
    Text {
        x: f32,
        y: f32,
        galley: Arc<egui::Galley>,
        color: Color32,
    },
    Line {
        a: Pos2,
        b: Pos2,
        width: f32,
    },
    Poly {
        pts: Vec<Pos2>,
        width: f32,
    },
    Disc {
        c: Pos2,
        r: f32,
        filled: bool,
        width: f32,
    },
}

struct LBox {
    width: f32,
    /// Distance above the baseline (positive).
    ascent: f32,
    /// Distance below the baseline (positive).
    descent: f32,
    draw: Draw,
}

impl LBox {
    fn empty() -> Self {
        Self {
            width: 0.0,
            ascent: 0.0,
            descent: 0.0,
            draw: Draw::Group(Vec::new()),
        }
    }
    fn height(&self) -> f32 {
        self.ascent + self.descent
    }
}

struct Layouter<'a> {
    ctx: &'a egui::Context,
    color: Color32,
}

impl Layouter<'_> {
    fn text(&self, s: &str, px: f32, color: Color32) -> (Arc<egui::Galley>, f32, f32) {
        let galley = self
            .ctx
            .fonts_mut(|f| f.layout_no_wrap(s.to_string(), FontId::proportional(px), color));
        let h = galley.size().y;
        (galley, h * 0.76, h * 0.26)
    }

    fn layout(&self, node: &Node, px: f32, display: bool) -> LBox {
        match node {
            Node::Row(nodes) => {
                let mut out = LBox::empty();
                let mut x = 0.0;
                let mut children = Vec::new();
                for n in nodes {
                    let b = self.layout(n, px, display);
                    children.push((x, b.draw));
                    x += b.width;
                    out.ascent = out.ascent.max(b.ascent);
                    out.descent = out.descent.max(b.descent);
                }
                out.width = x;
                out.draw = Draw::Group(children);
                out
            }
            Node::Text(s, kind) => {
                if s.is_empty() {
                    return LBox::empty();
                }
                let size = match kind {
                    TextKind::Variable => px,
                    TextKind::Upright => px,
                };
                let (galley, asc, desc) = self.text(s, size, self.color);
                LBox {
                    width: galley.size().x,
                    ascent: asc,
                    descent: desc,
                    draw: Draw::Text {
                        x: 0.0,
                        y: -asc,
                        galley,
                        color: self.color,
                    },
                }
            }
            Node::Space(n) => LBox {
                width: n * px,
                ..LBox::empty()
            },
            Node::Frac(num, den) => {
                let part_px = if display { px * 0.95 } else { px * 0.78 };
                let n = self.layout(num, part_px, display);
                let d = self.layout(den, part_px, display);
                let axis = px * 0.27;
                let gap = px * 0.14;
                let thickness = (px * 0.055).max(0.8);
                let pad = px * 0.16;
                let width = n.width.max(d.width) + pad * 2.0;
                let rule_y = -axis;
                let n_dy = rule_y - thickness / 2.0 - gap - n.descent;
                let d_dy = rule_y + thickness / 2.0 + gap + d.ascent;
                let n_x = (width - n.width) / 2.0;
                let d_x = (width - d.width) / 2.0;
                let ascent = (-n_dy + n.ascent).max(axis + thickness / 2.0);
                let descent = (d_dy + d.descent).max(-axis + thickness / 2.0);
                LBox {
                    width,
                    ascent,
                    descent,
                    draw: Draw::Group(vec![
                        (n_x, shift(n.draw, 0.0, n_dy)),
                        (
                            0.0,
                            Draw::Line {
                                a: Pos2::new(pad * 0.4, rule_y),
                                b: Pos2::new(width - pad * 0.4, rule_y),
                                width: thickness,
                            },
                        ),
                        (d_x, shift(d.draw, 0.0, d_dy)),
                    ]),
                }
            }
            Node::Scripts { base, sup, sub } => {
                let b = self.layout(base, px, display);
                let script_px = px * 0.68;
                let s_up = sup.as_ref().map(|s| self.layout(s, script_px, false));
                let s_dn = sub.as_ref().map(|s| self.layout(s, script_px, false));
                let gap = px * 0.03;
                let mut width = b.width;
                let mut children = vec![(0.0, b.draw)];
                let sup_raise = px * 0.40;
                let sub_drop = px * 0.22;
                let mut ascent = b.ascent;
                let mut descent = b.descent;
                if let Some(s) = s_up {
                    let x = b.width + gap;
                    ascent = ascent.max(sup_raise + s.ascent);
                    width = width.max(x + s.width);
                    children.push((x, shift(s.draw, 0.0, -sup_raise)));
                }
                if let Some(s) = s_dn {
                    let x = b.width + gap;
                    descent = descent.max(sub_drop + s.descent);
                    width = width.max(x + s.width);
                    children.push((x, shift(s.draw, 0.0, sub_drop)));
                }
                LBox {
                    width,
                    ascent,
                    descent,
                    draw: Draw::Group(children),
                }
            }
            Node::Sqrt { index, body } => {
                let b = self.layout(body, px, display);
                let thickness = (px * 0.055).max(0.8);
                let gap = px * 0.12;
                let rad_w = px * 0.62;
                let top = -(b.ascent + gap + thickness);
                let pts = vec![
                    Pos2::new(0.0, -b.ascent * 0.42),
                    Pos2::new(px * 0.14, -b.ascent * 0.40),
                    Pos2::new(px * 0.28, b.descent * 0.2),
                    Pos2::new(px * 0.46, top),
                ];
                let mut children: Vec<(f32, Draw)> = vec![
                    (
                        0.0,
                        Draw::Poly {
                            pts,
                            width: thickness,
                        },
                    ),
                    (
                        0.0,
                        Draw::Line {
                            a: Pos2::new(px * 0.46, top),
                            b: Pos2::new(rad_w + b.width + px * 0.08, top),
                            width: thickness,
                        },
                    ),
                    (rad_w, b.draw),
                ];
                let mut ascent = b.ascent + gap + thickness;
                let mut descent = b.descent;
                let mut x_extra = 0.0;
                if let Some(idx) = index {
                    let il = self.layout(idx, px * 0.5, false);
                    let iy = top + il.ascent * 0.6;
                    children.push((px * 0.12, shift(il.draw, 0.0, iy)));
                    x_extra = il.width * 0.5;
                }
                let _ = &mut ascent;
                let _ = &mut descent;
                LBox {
                    width: rad_w + b.width + px * 0.08 + x_extra,
                    ascent,
                    descent,
                    draw: Draw::Group(children),
                }
            }
            Node::Delim { left, right, body } => {
                let b = self.layout(body, px, display);
                let pad = px * 0.16;
                let dw = px * 0.36;
                let top = -(b.ascent + px * 0.08);
                let bottom = b.descent + px * 0.08;
                let mut children: Vec<(f32, Draw)> = Vec::new();
                let mut x = 0.0;
                if !left.is_empty() {
                    if let Some(d) = self.delimiter(left, dw, top, bottom, px) {
                        children.push((0.0, d));
                    }
                    x += dw;
                }
                x += pad;
                children.push((x, b.draw));
                x += b.width + pad;
                if !right.is_empty() {
                    if let Some(d) = self.delimiter(right, dw, top, bottom, px) {
                        children.push((x, d));
                    }
                    x += dw;
                }
                LBox {
                    width: x,
                    ascent: b.ascent + px * 0.1,
                    descent: b.descent + px * 0.1,
                    draw: Draw::Group(children),
                }
            }
            Node::BigOp {
                symbol,
                limits,
                sup,
                sub,
            } => {
                let op_px = if display { px * 1.6 } else { px * 1.18 };
                let (galley, asc, desc) = self.text(symbol, op_px, self.color);
                let op_w = galley.size().x;
                let op = LBox {
                    width: op_w,
                    ascent: asc,
                    descent: desc,
                    draw: Draw::Text {
                        x: 0.0,
                        y: -asc,
                        galley,
                        color: self.color,
                    },
                };
                let script_px = px * 0.66;
                let s_up = sup.as_ref().map(|s| self.layout(s, script_px, false));
                let s_dn = sub.as_ref().map(|s| self.layout(s, script_px, false));
                let is_integral = symbol == "∫" || symbol == "∮" || symbol == "∬" || symbol == "∭";
                let limits_above = display && *limits && !is_integral;
                if limits_above {
                    let mut width = op.width;
                    let mut children = vec![(0.0, op.draw)];
                    let mut ascent = op.ascent;
                    let mut descent = op.descent;
                    if let Some(s) = s_up {
                        let x = (op.width - s.width) / 2.0;
                        let dy = -(op.ascent + px * 0.10 + s.descent);
                        ascent = ascent.max(op.ascent + px * 0.10 + s.height());
                        children.push((x, shift(s.draw, 0.0, dy)));
                        width = width.max(s.width);
                    }
                    if let Some(s) = s_dn {
                        let x = (op.width - s.width) / 2.0;
                        let dy = op.descent + px * 0.10 + s.ascent;
                        descent = descent.max(op.descent + px * 0.10 + s.height());
                        children.push((x, shift(s.draw, 0.0, dy)));
                        width = width.max(s.width);
                    }
                    LBox {
                        width,
                        ascent,
                        descent,
                        draw: Draw::Group(children),
                    }
                } else {
                    let gap = px * 0.04;
                    let mut width = op.width;
                    let mut children = vec![(0.0, op.draw)];
                    let mut ascent = op.ascent;
                    let mut descent = op.descent;
                    let raise = px * 0.42;
                    let drop = px * 0.24;
                    if let Some(s) = s_up {
                        let x = op.width + gap;
                        width = width.max(x + s.width);
                        ascent = ascent.max(raise + s.ascent);
                        children.push((x, shift(s.draw, 0.0, -raise)));
                    }
                    if let Some(s) = s_dn {
                        let x = op.width + gap;
                        width = width.max(x + s.width);
                        descent = descent.max(drop + s.descent);
                        children.push((x, shift(s.draw, 0.0, drop)));
                    }
                    LBox {
                        width,
                        ascent,
                        descent,
                        draw: Draw::Group(children),
                    }
                }
            }
            Node::Accent { kind, body } => {
                let b = self.layout(body, px, display);
                let thickness = (px * 0.055).max(0.8);
                let mut children = vec![(0.0, b.draw)];
                let mut extra = px * 0.12;
                let cx = b.width / 2.0;
                let top = -(b.ascent + px * 0.14);
                match kind {
                    AccentKind::Bar | AccentKind::Overline => {
                        children.push((
                            0.0,
                            Draw::Line {
                                a: Pos2::new(px * 0.04, top),
                                b: Pos2::new((b.width - px * 0.04).max(px * 0.04), top),
                                width: thickness,
                            },
                        ));
                        extra = px * 0.18;
                    }
                    AccentKind::Hat => {
                        let w = (b.width * 0.6).clamp(px * 0.2, px * 0.7);
                        children.push((
                            0.0,
                            Draw::Poly {
                                pts: vec![
                                    Pos2::new(cx - w / 2.0, top + px * 0.12),
                                    Pos2::new(cx, top),
                                    Pos2::new(cx + w / 2.0, top + px * 0.12),
                                ],
                                width: thickness,
                            },
                        ));
                    }
                    AccentKind::Vec => {
                        let w = (b.width * 0.7).clamp(px * 0.24, px * 0.8);
                        children.push((
                            0.0,
                            Draw::Line {
                                a: Pos2::new(cx - w / 2.0, top + px * 0.06),
                                b: Pos2::new(cx + w / 2.0, top + px * 0.06),
                                width: thickness,
                            },
                        ));
                        children.push((
                            0.0,
                            Draw::Poly {
                                pts: vec![
                                    Pos2::new(
                                        cx + w / 2.0 - px * 0.14,
                                        top + px * 0.06 - px * 0.09,
                                    ),
                                    Pos2::new(cx + w / 2.0, top + px * 0.06),
                                    Pos2::new(
                                        cx + w / 2.0 - px * 0.14,
                                        top + px * 0.06 + px * 0.09,
                                    ),
                                ],
                                width: thickness,
                            },
                        ));
                    }
                    AccentKind::Tilde => {
                        let w = (b.width * 0.7).clamp(px * 0.24, px * 0.8);
                        let pts = vec![
                            Pos2::new(cx - w / 2.0, top + px * 0.06),
                            Pos2::new(cx - w / 4.0, top - px * 0.02),
                            Pos2::new(cx, top + px * 0.06),
                            Pos2::new(cx + w / 4.0, top + px * 0.14),
                            Pos2::new(cx + w / 2.0, top + px * 0.06),
                        ];
                        children.push((
                            0.0,
                            Draw::Poly {
                                pts,
                                width: thickness,
                            },
                        ));
                    }
                    AccentKind::Dot => {
                        children.push((
                            0.0,
                            Draw::Disc {
                                c: Pos2::new(cx, top + px * 0.08),
                                r: (px * 0.055).max(1.0),
                                filled: true,
                                width: 0.0,
                            },
                        ));
                    }
                }
                LBox {
                    width: b.width.max(px * 0.2),
                    ascent: b.ascent + extra,
                    descent: b.descent,
                    draw: Draw::Group(children),
                }
            }
            Node::Matrix { env, rows } => {
                let cell_px = px * 0.95;
                let laid: Vec<Vec<LBox>> = rows
                    .iter()
                    .map(|r| r.iter().map(|c| self.layout(c, cell_px, display)).collect())
                    .collect();
                let cols = laid.iter().map(|r| r.len()).max().unwrap_or(0);
                let mut col_w = vec![0.0f32; cols];
                for r in &laid {
                    for (i, c) in r.iter().enumerate() {
                        col_w[i] = col_w[i].max(c.width);
                    }
                }
                let col_gap = px * 0.75;
                let row_gap = px * 0.42;
                let mut row_asc = Vec::with_capacity(laid.len());
                let mut row_desc = Vec::with_capacity(laid.len());
                for r in &laid {
                    let a = r.iter().map(|c| c.ascent).fold(0.0f32, f32::max);
                    let d = r.iter().map(|c| c.descent).fold(0.0f32, f32::max);
                    row_asc.push(a.max(px * 0.55));
                    row_desc.push(d.max(px * 0.2));
                }
                let total_w: f32 =
                    col_w.iter().sum::<f32>() + col_gap * (cols.saturating_sub(1)) as f32;
                let total_h: f32 = row_asc
                    .iter()
                    .zip(row_desc.iter())
                    .map(|(a, d)| a + d)
                    .sum::<f32>()
                    + row_gap * laid.len().saturating_sub(1) as f32;
                let axis = px * 0.27;
                let total_ascent = total_h / 2.0 + axis;
                let total_descent = total_h / 2.0 - axis;
                let mut children: Vec<(f32, Draw)> = Vec::new();
                let mut y = -total_ascent;
                for (ri, r) in laid.into_iter().enumerate() {
                    let row_h = row_asc[ri] + row_desc[ri];
                    let baseline = y + row_asc[ri];
                    let mut x = 0.0;
                    for (ci, c) in r.into_iter().enumerate() {
                        let cell_x = x + (col_w[ci] - c.width) / 2.0;
                        children.push((cell_x, shift(c.draw, 0.0, baseline)));
                        x += col_w[ci] + col_gap;
                    }
                    y += row_h + row_gap;
                }
                // Delimiters
                let pad = px * 0.18;
                let dw = px * 0.4;
                let (left, right) = match env.as_str() {
                    "pmatrix" => ("(", ")"),
                    "bmatrix" => ("[", "]"),
                    "vmatrix" => ("|", "|"),
                    "Vmatrix" => ("‖", "‖"),
                    "Bmatrix" => ("{", "}"),
                    "cases" => ("{", ""),
                    _ => ("", ""),
                };
                let top = -total_ascent;
                let bottom = total_descent;
                let mut x0 = 0.0;
                let mut total = total_w;
                if !left.is_empty() {
                    if let Some(d) = self.delimiter(left, dw, top, bottom, px) {
                        children.push((0.0, d));
                    }
                    x0 = dw + pad;
                    total += dw + pad;
                }
                if !right.is_empty() {
                    if let Some(d) = self.delimiter(right, dw, top, bottom, px) {
                        children.push((x0 + total_w + pad, d));
                    }
                    total += dw + pad;
                }
                let shifted: Vec<(f32, Draw)> =
                    children.into_iter().map(|(x, d)| (x + x0, d)).collect();
                LBox {
                    width: total,
                    ascent: total_ascent + px * 0.05,
                    descent: total_descent + px * 0.05,
                    draw: Draw::Group(shifted),
                }
            }
        }
    }

    /// Build a stretchy delimiter glyph occupying `[top, bottom]` in a box
    /// `dw` wide, with x coordinates relative to the left edge of the box.
    fn delimiter(&self, glyph: &str, dw: f32, top: f32, bottom: f32, px: f32) -> Option<Draw> {
        let thickness = (px * 0.06).max(0.9);
        let mid_y = (top + bottom) / 2.0;
        let pad = px * 0.1;
        let t = top - pad;
        let b = bottom + pad;
        let hh = (b - t).max(px * 0.6);
        match glyph {
            "(" | ")" => {
                let dir: f32 = if glyph == "(" { 1.0 } else { -1.0 };
                let cx = if glyph == "(" { dw * 0.9 } else { dw * 0.1 };
                let bulge = dw * 0.72 * dir;
                let n = 14;
                let mut pts = Vec::with_capacity(n + 1);
                for i in 0..=n {
                    let u = i as f32 / n as f32;
                    let s = u * 2.0 - 1.0;
                    let px_off = bulge * (1.0 - s * s);
                    pts.push(Pos2::new(cx - px_off, t + u * hh));
                }
                Some(Draw::Poly {
                    pts,
                    width: thickness,
                })
            }
            "[" | "]" => {
                let left = glyph == "[";
                let outer = if left { dw * 0.55 } else { dw * 0.45 };
                let tick = dw * 0.42;
                let mut pts = Vec::new();
                if left {
                    pts.push(Pos2::new(outer + tick, t));
                    pts.push(Pos2::new(outer, t));
                    pts.push(Pos2::new(outer, b));
                    pts.push(Pos2::new(outer + tick, b));
                } else {
                    pts.push(Pos2::new(outer - tick, t));
                    pts.push(Pos2::new(outer, t));
                    pts.push(Pos2::new(outer, b));
                    pts.push(Pos2::new(outer - tick, b));
                }
                Some(Draw::Poly {
                    pts,
                    width: thickness,
                })
            }
            "|" => Some(Draw::Line {
                a: Pos2::new(dw / 2.0, t),
                b: Pos2::new(dw / 2.0, b),
                width: thickness,
            }),
            "‖" => Some(Draw::Group(vec![
                (
                    0.0,
                    Draw::Line {
                        a: Pos2::new(dw * 0.3, t),
                        b: Pos2::new(dw * 0.3, b),
                        width: thickness,
                    },
                ),
                (
                    0.0,
                    Draw::Line {
                        a: Pos2::new(dw * 0.7, t),
                        b: Pos2::new(dw * 0.7, b),
                        width: thickness,
                    },
                ),
            ])),
            "{" | "}" => {
                let left = glyph == "{";
                let n = 18;
                let mut pts = Vec::new();
                let sign: f32 = if left { 1.0 } else { -1.0 };
                let cx = dw / 2.0;
                for i in 0..=n {
                    let u = i as f32 / n as f32;
                    let y = t + u * hh;
                    let s = u * 2.0 - 1.0;
                    let lobe = (1.0 - (s.abs() - 0.5).abs() * 2.0).clamp(0.0, 1.0);
                    let center_cusp = 1.0 - ((u - 0.5).abs() * 12.0).min(1.0);
                    let off = dw * 0.32 * lobe + dw * 0.16 * center_cusp;
                    pts.push(Pos2::new(cx + sign * (off - dw * 0.16), y));
                }
                Some(Draw::Poly {
                    pts,
                    width: thickness,
                })
            }
            "⟨" | "⟩" => {
                let left = glyph == "⟨";
                let outer = if left { dw * 0.8 } else { dw * 0.2 };
                let inner = if left { dw * 0.15 } else { dw * 0.85 };
                Some(Draw::Poly {
                    pts: vec![
                        Pos2::new(outer, t),
                        Pos2::new(inner, mid_y),
                        Pos2::new(outer, b),
                    ],
                    width: thickness,
                })
            }
            _ => None,
        }
    }
}

fn shift(draw: Draw, dx: f32, dy: f32) -> Draw {
    match draw {
        Draw::Group(children) => Draw::Group(
            children
                .into_iter()
                .map(|(x, d)| (x + dx, shift(d, 0.0, dy)))
                .collect(),
        ),
        Draw::Text {
            x,
            y,
            galley,
            color,
        } => Draw::Text {
            x: x + dx,
            y: y + dy,
            galley,
            color,
        },
        Draw::Line { a, b, width } => Draw::Line {
            a: a + Vec2::new(dx, dy),
            b: b + Vec2::new(dx, dy),
            width,
        },
        Draw::Poly { pts, width } => Draw::Poly {
            pts: pts.into_iter().map(|p| p + Vec2::new(dx, dy)).collect(),
            width,
        },
        Draw::Disc {
            c,
            r,
            filled,
            width,
        } => Draw::Disc {
            c: c + Vec2::new(dx, dy),
            r,
            filled,
            width,
        },
    }
}

fn paint(painter: &egui::Painter, draw: &Draw, origin: Pos2, color: Color32, stroke_scale: f32) {
    match draw {
        Draw::Group(children) => {
            for (dx, d) in children {
                paint(
                    painter,
                    d,
                    origin + Vec2::new(*dx, 0.0),
                    color,
                    stroke_scale,
                );
            }
        }
        Draw::Text {
            x,
            y,
            galley,
            color: c,
        } => {
            painter.galley(origin + Vec2::new(*x, *y), galley.clone(), *c);
        }
        Draw::Line { a, b, width } => {
            painter.line_segment(
                [origin + a.to_vec2(), origin + b.to_vec2()],
                Stroke::new((width * stroke_scale).max(0.6), color),
            );
        }
        Draw::Poly { pts, width } => {
            let abs: Vec<Pos2> = pts.iter().map(|p| origin + p.to_vec2()).collect();
            if abs.len() >= 2 {
                painter.add(Shape::line(
                    abs,
                    Stroke::new((width * stroke_scale).max(0.6), color),
                ));
            }
        }
        Draw::Disc {
            c,
            r,
            filled,
            width,
        } => {
            if *filled {
                painter.circle_filled(origin + c.to_vec2(), *r, color);
            } else {
                painter.circle_stroke(
                    origin + c.to_vec2(),
                    *r,
                    Stroke::new((width * stroke_scale).max(0.6), color),
                );
            }
        }
    }
}

/// Measure math without painting using only the context's font atlas.
/// Returns the box size (width, height) for the given style.
pub fn math_size_for(ctx: &egui::Context, style: &MathStyle, src: &str, display: bool) -> Vec2 {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return Vec2::new(0.0, style.font_px);
    }
    let (b, px, _pad_y, _height) = layout_math(ctx, trimmed, display, style);
    let pad_y = px * 0.14;
    Vec2::new(b.width.max(1.0), (b.height() + pad_y * 2.0).max(px * 0.9))
}

/// Measure math without painting. Returns (width, height).
pub fn math_size(ui: &Ui, src: &str, display: bool, style: &MathStyle) -> Vec2 {
    math_size_for(ui.ctx(), style, src, display)
}

fn layout_math(
    ctx: &egui::Context,
    trimmed: &str,
    display: bool,
    style: &MathStyle,
) -> (LBox, f32, f32, f32) {
    let node = parse_latex(trimmed);
    let px = if display {
        style.font_px * 1.06
    } else {
        style.font_px
    };
    let layouter = Layouter {
        ctx,
        color: style.color,
    };
    let b = layouter.layout(&node, px, display);
    let pad_y = px * 0.14;
    let height = (b.height() + pad_y * 2.0).max(px * 0.9);
    (b, px, pad_y, height)
}

/// Paint a laid-out math box inside `rect`, centered horizontally, scaled down
/// uniformly if it does not fit the rect width.
fn paint_math(
    painter: &egui::Painter,
    b: &LBox,
    pad_y: f32,
    rect: Rect,
    display: bool,
    style: &MathStyle,
) {
    let avail = rect.width();
    let (scale, x_offset) = if display && b.width > avail - 0.5 {
        let s = (avail / b.width.max(1.0)).clamp(0.35, 1.0);
        (s, (avail - b.width * s) * 0.5)
    } else if display {
        (1.0, (avail - b.width).max(0.0) * 0.5)
    } else {
        (1.0, 0.0)
    };
    let origin = Pos2::new(
        rect.left() + x_offset,
        rect.top() + pad_y + b.ascent * scale,
    );
    let clipped = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    if (scale - 1.0).abs() < 1e-3 {
        paint(&clipped, &b.draw, origin, style.color, 1.0);
    } else {
        let scaled = scale_draw(&b.draw, scale);
        paint(&clipped, &scaled, origin, style.color, scale.max(0.6));
    }
}

/// Layout and paint `src` into exactly `width` × measured-height space in `ui`.
/// Display math is centered horizontally within `width` (and scaled down
/// uniformly if it is wider than the available space). Returns the height used.
pub fn show_math_in(ui: &mut Ui, src: &str, width: f32, display: bool, style: &MathStyle) -> f32 {
    let trimmed = src.trim();
    let width = width.max(1.0);
    if trimmed.is_empty() {
        let (_rect, _response) =
            ui.allocate_exact_size(Vec2::new(width, style.font_px), Sense::hover());
        return style.font_px;
    }
    let (b, _px, pad_y, height) = layout_math(ui.ctx(), trimmed, display, style);
    let (rect, _response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    paint_math(ui.painter(), &b, pad_y, rect, display, style);
    height
}

/// Render `src` (LaTeX math without surrounding `$`) into `ui`.
pub fn show_math(ui: &mut Ui, src: &str, display: bool, style: &MathStyle) -> Response {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        let (_rect, response) =
            ui.allocate_exact_size(Vec2::new(0.0, style.font_px), Sense::hover());
        return response;
    }
    let (b, _px, pad_y, height) = layout_math(ui.ctx(), trimmed, display, style);
    let width = b.width.max(1.0);
    let available = ui.available_width();
    let alloc_w = if display && available.is_finite() && available > width {
        available
    } else {
        width
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(alloc_w, height), Sense::hover());
    paint_math(ui.painter(), &b, pad_y, rect, display, style);
    response
}

fn scale_draw(draw: &Draw, s: f32) -> Draw {
    match draw {
        Draw::Group(children) => Draw::Group(
            children
                .iter()
                .map(|(x, d)| (x * s, scale_draw(d, s)))
                .collect(),
        ),
        Draw::Text {
            x,
            y,
            galley,
            color,
        } => {
            // Galley sizes are fixed; for the rare fit-to-width case we scale
            // the placement and keep the glyphs (they are small overflow risk
            // only for extremely wide formulas).
            Draw::Text {
                x: x * s,
                y: y * s,
                galley: galley.clone(),
                color: *color,
            }
        }
        Draw::Line { a, b, width } => Draw::Line {
            a: *a * s,
            b: *b * s,
            width: width * s,
        },
        Draw::Poly { pts, width } => Draw::Poly {
            pts: pts.iter().map(|p| *p * s).collect(),
            width: width * s,
        },
        Draw::Disc {
            c,
            r,
            filled,
            width,
        } => Draw::Disc {
            c: *c * s,
            r: r * s,
            filled: *filled,
            width: width * s,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(src: &str, display: bool) -> bool {
        let mut ok = false;
        egui::__run_test_ui(|ui| {
            let r = show_math(ui, src, display, &MathStyle::default());
            ok = r.rect.width() > 0.0 || src.trim().is_empty();
        });
        ok
    }

    #[test]
    fn parses_scripts_and_fractions() {
        let n = parse_latex("x_i^2 + \\frac{a}{b}");
        let Node::Row(nodes) = n else { panic!() };
        assert!(nodes.iter().any(|n| matches!(n, Node::Scripts { .. })));
        assert!(nodes.iter().any(|n| matches!(n, Node::Frac(..))));
    }

    #[test]
    fn parses_roots_delimiters_and_matrices() {
        let n = parse_latex("\\sqrt[3]{x} + \\left(\\frac{1}{x}\\right)");
        let Node::Row(nodes) = n else { panic!() };
        assert!(nodes
            .iter()
            .any(|n| matches!(n, Node::Sqrt { index: Some(_), .. })));
        assert!(nodes.iter().any(|n| matches!(n, Node::Delim { .. })));
        let m = parse_latex("\\begin{pmatrix}1&2\\\\3&4\\end{pmatrix}");
        let Node::Row(nodes) = m else { panic!() };
        match &nodes[0] {
            Node::Matrix { env, rows } => {
                assert_eq!(env, "pmatrix");
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].len(), 2);
            }
            other => panic!("expected matrix, got {other:?}"),
        }
    }

    #[test]
    fn unknown_commands_and_malformed_input_do_not_panic() {
        let n = parse_latex("\\foo{x} + \\frac{");
        let Node::Row(nodes) = n else { panic!() };
        assert!(nodes
            .iter()
            .any(|n| matches!(n, Node::Text(t, _) if t.contains("foo"))));
        assert!(render("\\frac{", true));
        assert!(render("}", false));
        assert!(render("x^^2", true));
        assert!(render("\\left( x", true));
    }

    #[test]
    fn renders_common_constructs_without_panicking() {
        for src in [
            "x^2",
            "\\frac{a}{b}",
            "\\sum_{i=1}^{n} i^2 = \\frac{n(n+1)(2n+1)}{6}",
            "\\begin{pmatrix}1&2\\\\3&4\\end{pmatrix}",
            "\\left(\\frac{1}{x}\\right)",
            "\\sqrt[3]{x}",
            "\\text{if } x \\ge 0",
            "\\int_0^\\infty e^{-x^2}\\,dx",
            "\\begin{cases} x & \\text{if } x \\ge 0 \\\\ -x & \\text{otherwise} \\end{cases}",
            "\\hat{x} + \\vec{v} + \\bar{y} + \\tilde{z}",
        ] {
            assert!(render(src, true), "display render failed for {src}");
            assert!(render(src, false), "inline render failed for {src}");
        }
    }

    #[test]
    fn size_is_positive_for_math() {
        egui::__run_test_ui(|ui| {
            let s = math_size(ui, "\\frac{a}{b}", true, &MathStyle::default());
            assert!(s.x > 0.0 && s.y > 0.0);
            let s2 = math_size(ui, "x", false, &MathStyle::default());
            assert!(s2.x > 0.0 && s2.y > 0.0);
        });
    }

    #[test]
    fn arbitrary_latex_never_panics() {
        let tokens = [
            "\\frac{",
            "}{",
            "\\sqrt",
            "[3]",
            "\\left(",
            "\\right)",
            "\\begin{pmatrix}",
            "\\end{pmatrix}",
            "&",
            "\\\\",
            "^",
            "_",
            "{",
            "}",
            "$",
            "%",
            "\\alpha",
            "\\sum_",
            "\\int",
            "\\text{if }",
            "x",
            "2",
            "+",
            "-",
            "=",
            "é",
            "😀",
            "中",
            "\\unknown",
            "\\(",
            "\\)",
            "\\{",
            "\\}",
            " ",
            "\t",
            "\\,",
        ];
        let mut seed: u64 = 0x9E3779B97F4A7C15;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        let mut corpus: Vec<String> = Vec::new();
        for _ in 0..300 {
            let len = 1 + next() % 16;
            let mut s = String::new();
            for _ in 0..len {
                s.push_str(tokens[next() % tokens.len()]);
            }
            corpus.push(s);
        }
        // Unbalanced / extreme nesting cases (far beyond MAX_DEPTH): must be
        // handled iteratively without recursion or panic.
        corpus.push("\\frac{".repeat(400));
        corpus.push("{".repeat(3000));
        corpus.push("\\left(".repeat(400));
        corpus.push("\\sqrt[".repeat(200));
        corpus.push("x^".repeat(300));
        corpus.push("\\begin{pmatrix}".to_string() + &"1&".repeat(40) + "\\end{pmatrix}");
        corpus.push("^".repeat(30));
        for src in &corpus {
            let _ = parse_latex(src);
        }
        egui::__run_test_ui(|ui| {
            let style = MathStyle::default();
            for src in corpus.iter().take(120) {
                let r = show_math(ui, src, true, &style);
                assert!(r.rect.width().is_finite() && r.rect.height().is_finite());
                let r = show_math(ui, src, false, &style);
                assert!(r.rect.width().is_finite() && r.rect.height().is_finite());
            }
        });
    }

    #[test]
    fn empty_input_is_safe() {
        assert!(render("", true));
        assert!(render("   ", false));
    }
}
