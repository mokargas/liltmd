//! Native LaTeX math renderer for egui.
//!
//! Parses a practical subset of LaTeX into a small box model and paints it
//! with the egui painter (text galleys plus vector rules, radicals, scalable
//! delimiters and accents). No web views and no extra dependencies.

use std::sync::Arc;

use egui::{Color32, FontId, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2};

use crate::cache::{font_probe, with_cache, FontProbe, LruCache};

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
    Stack {
        base: Box<Node>,
        over: Option<Box<Node>>,
        under: Option<Box<Node>>,
    },
    Substack(Vec<Vec<Node>>),
    Matrix {
        env: String,
        rows: Vec<Vec<Node>>,
        aligns: Vec<ColAlign>,
        v_rules: Vec<bool>,
        h_rules: Vec<HRule>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuleKind {
    Solid,
    Dashed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HRule {
    row: usize,
    cols: Option<(usize, usize)>,
    kind: RuleKind,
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

    fn parse_substack(&mut self) -> Node {
        self.skip_ws();
        if self.depth >= MAX_DEPTH {
            let _ = self.read_raw_braced();
            return Node::Row(Vec::new());
        }
        if self.peek() != Some('{') {
            let body = self.parse_group();
            return Node::Substack(vec![vec![body]]);
        }
        self.pos += 1;
        self.depth += 1;
        let node = self.parse_substack_inner();
        self.depth -= 1;
        node
    }

    fn parse_substack_inner(&mut self) -> Node {
        let mut lines: Vec<Vec<Node>> = Vec::new();
        let mut line: Vec<Node> = Vec::new();
        loop {
            self.skip_ws();
            let Some(c) = self.peek() else { break };
            if c == '}' {
                self.pos += 1;
                break;
            }
            if c == '\\' {
                let save = self.pos;
                self.pos += 1;
                let cmd = self.read_command();
                if cmd == "\\" {
                    lines.push(std::mem::take(&mut line));
                    continue;
                }
                self.pos = save;
            }
            if c == '&' {
                self.pos += 1;
                line.push(Node::Space(0.5));
                continue;
            }
            let atom = self.parse_atom();
            let atom = self.parse_scripts(atom);
            line.push(atom);
        }
        if !line.is_empty() || lines.is_empty() {
            lines.push(line);
        }
        Node::Substack(lines)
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
            "begin" => self.parse_environment(),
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
            "overset" | "stackrel" => {
                let over = self.parse_group();
                let base = self.parse_group();
                Node::Stack {
                    base: Box::new(base),
                    over: Some(Box::new(over)),
                    under: None,
                }
            }
            "underset" => {
                let under = self.parse_group();
                let base = self.parse_group();
                Node::Stack {
                    base: Box::new(base),
                    over: None,
                    under: Some(Box::new(under)),
                }
            }
            "substack" => self.parse_substack(),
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

    fn parse_environment(&mut self) -> Node {
        if self.depth >= MAX_DEPTH {
            self.skip_ws();
            let _ = self.read_raw_braced();
            return Node::Row(Vec::new());
        }
        self.depth += 1;
        let node = self.parse_environment_inner();
        self.depth -= 1;
        node
    }

    fn parse_environment_inner(&mut self) -> Node {
        self.skip_ws();
        let env = self.read_raw_braced();
        let is_array = env == "array";
        let mut preamble = String::new();
        let mut parsed_spec: Option<(Vec<ColAlign>, Vec<bool>)> = None;
        let mut spec_unsupported = false;
        if is_array {
            self.skip_ws();
            preamble = self.read_raw_braced();
            match parse_array_spec(&preamble) {
                Some(spec) => parsed_spec = Some(spec),
                None => spec_unsupported = true,
            }
        }
        let body_start = self.pos;
        let mut end_start: Option<usize> = None;
        let mut end_env = String::new();
        let mut rows: Vec<Vec<Node>> = Vec::new();
        let mut cells: Vec<Vec<Node>> = vec![Vec::new()];
        let mut h_rules: Vec<HRule> = Vec::new();
        let row_empty = |cells: &[Vec<Node>]| cells.len() == 1 && cells[0].is_empty();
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
                    end_start = Some(save);
                    self.skip_ws();
                    end_env = self.read_raw_braced();
                    break;
                } else if next_cmd == "\\" {
                    let done = std::mem::replace(&mut cells, vec![Vec::new()]);
                    rows.push(done.into_iter().map(Node::Row).collect());
                    continue;
                } else if (next_cmd == "hline" || next_cmd == "hdashline") && row_empty(&cells) {
                    h_rules.push(HRule {
                        row: rows.len(),
                        cols: None,
                        kind: if next_cmd == "hline" {
                            RuleKind::Solid
                        } else {
                            RuleKind::Dashed
                        },
                    });
                    continue;
                } else if next_cmd == "cline" && row_empty(&cells) {
                    self.skip_ws();
                    let arg = self.read_raw_braced();
                    if let Some((start, end)) = parse_cline_range(&arg) {
                        h_rules.push(HRule {
                            row: rows.len(),
                            cols: Some((start, end)),
                            kind: RuleKind::Solid,
                        });
                        continue;
                    }
                    self.pos = save;
                } else {
                    self.pos = save;
                }
            }
            if c == '&' {
                self.pos += 1;
                cells.push(Vec::new());
                continue;
            }
            let atom = self.parse_atom();
            let atom = self.parse_scripts(atom);
            if let Some(last) = cells.last_mut() {
                last.push(atom);
            }
        }
        if !row_empty(&cells) || rows.is_empty() {
            let done = std::mem::replace(&mut cells, vec![Vec::new()]);
            rows.push(done.into_iter().map(Node::Row).collect());
        }
        if spec_unsupported || !is_known_env(&env) {
            let end_pos = end_start.unwrap_or(self.pos).min(self.chars.len());
            let start = body_start.min(end_pos);
            let mut raw = String::from("\\begin{");
            raw.push_str(&env);
            raw.push('}');
            if is_array {
                raw.push('{');
                raw.push_str(&preamble);
                raw.push('}');
            }
            raw.extend(self.chars[start..end_pos].iter());
            if end_start.is_some() {
                raw.push_str("\\end{");
                raw.push_str(if end_env.is_empty() { &env } else { &end_env });
                raw.push('}');
            }
            return Node::Text(raw, TextKind::Upright);
        }
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        let (mut aligns, mut v_rules) = parsed_spec.unwrap_or_else(|| (Vec::new(), Vec::new()));
        if aligns.is_empty() {
            let default = if env == "cases" {
                ColAlign::Left
            } else {
                ColAlign::Center
            };
            aligns = vec![default; cols];
        } else if aligns.len() < cols {
            aligns.resize(cols, ColAlign::Center);
        } else {
            aligns.truncate(cols);
        }
        if v_rules.len() < cols + 1 {
            v_rules.resize(cols + 1, false);
        } else {
            v_rules.truncate(cols + 1);
        }
        Node::Matrix {
            env,
            rows,
            aligns,
            v_rules,
            h_rules,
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

fn is_known_env(env: &str) -> bool {
    matches!(
        env,
        "matrix"
            | "pmatrix"
            | "bmatrix"
            | "Bmatrix"
            | "vmatrix"
            | "Vmatrix"
            | "smallmatrix"
            | "array"
            | "cases"
            | "aligned"
            | "align"
            | "align*"
            | "gathered"
            | "gather"
            | "gather*"
            | "split"
            | "eqnarray"
            | "eqnarray*"
            | "multline"
            | "multline*"
    )
}

fn parse_array_spec(spec: &str) -> Option<(Vec<ColAlign>, Vec<bool>)> {
    let mut aligns = Vec::new();
    let mut v_rules = vec![false];
    for ch in spec.chars() {
        match ch {
            'l' | 'c' | 'r' => {
                aligns.push(match ch {
                    'l' => ColAlign::Left,
                    'c' => ColAlign::Center,
                    _ => ColAlign::Right,
                });
                v_rules.push(false);
            }
            '|' => {
                if let Some(last) = v_rules.last_mut() {
                    *last = true;
                }
            }
            c if c.is_whitespace() => {}
            _ => return None,
        }
    }
    Some((aligns, v_rules))
}

fn parse_cline_range(arg: &str) -> Option<(usize, usize)> {
    let (a, b) = arg.trim().split_once('-')?;
    let a: usize = a.trim().parse().ok()?;
    let b: usize = b.trim().parse().ok()?;
    if a == 0 || b < a {
        return None;
    }
    Some((a - 1, b - 1))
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
        text: String,
        font_px: f32,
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
    fn text(&self, s: &str, px: f32, color: Color32) -> (f32, f32, f32) {
        let galley = self
            .ctx
            .fonts_mut(|f| f.layout_no_wrap(s.to_string(), FontId::proportional(px), color));
        let w = galley.size().x;
        let h = galley.size().y;
        (w, h * 0.76, h * 0.26)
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
                let (width, asc, desc) = self.text(s, size, self.color);
                LBox {
                    width,
                    ascent: asc,
                    descent: desc,
                    draw: Draw::Text {
                        x: 0.0,
                        y: -asc,
                        text: s.clone(),
                        font_px: size,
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
                let (op_w, asc, desc) = self.text(symbol, op_px, self.color);
                let op = LBox {
                    width: op_w,
                    ascent: asc,
                    descent: desc,
                    draw: Draw::Text {
                        x: 0.0,
                        y: -asc,
                        text: symbol.clone(),
                        font_px: op_px,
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
            Node::Stack { base, over, under } => {
                let b = self.layout(base, px, display);
                let script_px = px * 0.72;
                let s_over = over.as_ref().map(|n| self.layout(n, script_px, display));
                let s_under = under.as_ref().map(|n| self.layout(n, script_px, display));
                let gap = px * 0.10;
                let mut width = b.width;
                if let Some(s) = &s_over {
                    width = width.max(s.width);
                }
                if let Some(s) = &s_under {
                    width = width.max(s.width);
                }
                let mut children = vec![((width - b.width) / 2.0, b.draw)];
                let mut ascent = b.ascent;
                let mut descent = b.descent;
                if let Some(s) = s_over {
                    let dy = -b.ascent - gap - s.descent;
                    ascent = ascent.max(-dy + s.ascent);
                    let x = (width - s.width) / 2.0;
                    children.push((x, shift(s.draw, 0.0, dy)));
                }
                if let Some(s) = s_under {
                    let dy = b.descent + gap + s.ascent;
                    descent = descent.max(dy + s.descent);
                    let x = (width - s.width) / 2.0;
                    children.push((x, shift(s.draw, 0.0, dy)));
                }
                LBox {
                    width,
                    ascent,
                    descent,
                    draw: Draw::Group(children),
                }
            }
            Node::Substack(lines) => {
                let line_px = px * 0.9;
                let gap = px * 0.14;
                let laid: Vec<LBox> = lines
                    .iter()
                    .map(|line| self.layout(&Node::Row(line.clone()), line_px, display))
                    .collect();
                let width = laid.iter().map(|l| l.width).fold(0.0f32, f32::max);
                let total_h: f32 = laid.iter().map(|l| l.height()).sum::<f32>()
                    + gap * laid.len().saturating_sub(1) as f32;
                let axis = px * 0.27;
                let ascent = (total_h / 2.0 + axis).max(0.0);
                let descent = (total_h - ascent).max(0.0);
                let mut children: Vec<(f32, Draw)> = Vec::new();
                let mut y = -ascent;
                for l in laid {
                    let x = (width - l.width) / 2.0;
                    let baseline = y + l.ascent;
                    let lh = l.height();
                    children.push((x, shift(l.draw, 0.0, baseline)));
                    y += lh + gap;
                }
                LBox {
                    width,
                    ascent,
                    descent,
                    draw: Draw::Group(children),
                }
            }
            Node::Matrix {
                env,
                rows,
                aligns,
                v_rules,
                h_rules,
            } => {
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
                let n_rows = laid.len();
                let rule_thickness = (px * 0.045).max(0.7);
                let rule_band = px * 0.22;
                let has_rule_at = |b: usize| h_rules.iter().any(|r| r.row == b);
                let top_band = if has_rule_at(0) { rule_band } else { 0.0 };
                let bottom_band = if has_rule_at(n_rows) { rule_band } else { 0.0 };
                let between: Vec<f32> = (1..n_rows)
                    .map(|b| row_gap + if has_rule_at(b) { rule_band } else { 0.0 })
                    .collect();
                let total_w: f32 =
                    col_w.iter().sum::<f32>() + col_gap * (cols.saturating_sub(1)) as f32;
                let total_h: f32 = top_band
                    + bottom_band
                    + row_asc
                        .iter()
                        .zip(row_desc.iter())
                        .map(|(a, d)| a + d)
                        .sum::<f32>()
                    + between.iter().sum::<f32>();
                let axis = px * 0.27;
                let total_ascent = total_h / 2.0 + axis;
                let total_descent = total_h / 2.0 - axis;
                let mut col_x = vec![0.0f32; cols];
                let mut x_cursor = 0.0f32;
                for ci in 0..cols {
                    col_x[ci] = x_cursor;
                    x_cursor += col_w[ci] + col_gap;
                }
                let mut content: Vec<(f32, Draw)> = Vec::new();
                let mut row_top = -total_ascent + top_band;
                let mut row_tops = Vec::with_capacity(n_rows);
                let mut row_bottoms = Vec::with_capacity(n_rows);
                for (ri, r) in laid.into_iter().enumerate() {
                    row_tops.push(row_top);
                    let baseline = row_top + row_asc[ri];
                    for (ci, c) in r.into_iter().enumerate() {
                        let cw = col_w[ci];
                        let align = aligns.get(ci).copied().unwrap_or(ColAlign::Center);
                        let offset = match align {
                            ColAlign::Left => 0.0,
                            ColAlign::Center => (cw - c.width) / 2.0,
                            ColAlign::Right => cw - c.width,
                        };
                        content.push((col_x[ci] + offset, shift(c.draw, 0.0, baseline)));
                    }
                    row_top += row_asc[ri] + row_desc[ri];
                    row_bottoms.push(row_top);
                    if ri + 1 < n_rows {
                        row_top += between[ri];
                    }
                }
                for rule in h_rules {
                    let y = if rule.row == 0 {
                        row_tops
                            .first()
                            .map(|t| *t - top_band / 2.0)
                            .unwrap_or(-total_ascent)
                    } else if rule.row >= n_rows {
                        row_bottoms
                            .last()
                            .map(|b| *b + bottom_band / 2.0)
                            .unwrap_or(total_descent)
                    } else {
                        (row_bottoms[rule.row - 1] + row_tops[rule.row]) / 2.0
                    };
                    let (x0, x1) = match rule.cols {
                        Some((a, b)) if cols > 0 => {
                            let a = a.min(cols - 1);
                            let b = b.min(cols - 1);
                            if a > b {
                                (0.0, total_w)
                            } else {
                                (col_x[a], col_x[b] + col_w[b])
                            }
                        }
                        _ => (0.0, total_w),
                    };
                    if x1 > x0 + 0.01 {
                        match rule.kind {
                            RuleKind::Solid => content.push((
                                0.0,
                                Draw::Line {
                                    a: Pos2::new(x0, y),
                                    b: Pos2::new(x1, y),
                                    width: rule_thickness,
                                },
                            )),
                            RuleKind::Dashed => content.push((
                                0.0,
                                dashed_hline(
                                    x0,
                                    x1,
                                    y,
                                    rule_thickness,
                                    (px * 0.22).max(0.8),
                                    (px * 0.16).max(0.6),
                                ),
                            )),
                        }
                    }
                }
                let v_top = row_tops
                    .first()
                    .map(|t| {
                        if top_band > 0.0 {
                            *t - top_band / 2.0
                        } else {
                            *t
                        }
                    })
                    .unwrap_or(-total_ascent);
                let v_bottom = row_bottoms
                    .last()
                    .map(|b| {
                        if bottom_band > 0.0 {
                            *b + bottom_band / 2.0
                        } else {
                            *b
                        }
                    })
                    .unwrap_or(total_descent);
                for (b, has_rule) in v_rules.iter().take(cols + 1).enumerate() {
                    if *has_rule {
                        let x = if b == 0 {
                            0.0
                        } else if b >= cols {
                            total_w
                        } else {
                            col_x[b] - col_gap / 2.0
                        };
                        content.push((
                            0.0,
                            Draw::Line {
                                a: Pos2::new(x, v_top),
                                b: Pos2::new(x, v_bottom),
                                width: rule_thickness,
                            },
                        ));
                    }
                }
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
                let content_x = if left.is_empty() { 0.0 } else { dw + pad };
                let mut children: Vec<(f32, Draw)> = Vec::new();
                if !left.is_empty() {
                    if let Some(d) = self.delimiter(left, dw, top, bottom, px) {
                        children.push((0.0, d));
                    }
                }
                for (x, d) in content {
                    children.push((x + content_x, d));
                }
                let mut total = content_x + total_w;
                if !right.is_empty() {
                    if let Some(d) = self.delimiter(right, dw, top, bottom, px) {
                        children.push((content_x + total_w + pad, d));
                    }
                    total += dw + pad;
                }
                LBox {
                    width: total,
                    ascent: total_ascent + px * 0.05,
                    descent: total_descent + px * 0.05,
                    draw: Draw::Group(children),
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
            text,
            font_px,
            color,
        } => Draw::Text {
            x: x + dx,
            y: y + dy,
            text,
            font_px,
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

fn dashed_hline(x0: f32, x1: f32, y: f32, width: f32, dash: f32, gap: f32) -> Draw {
    let dash = dash.max(0.5);
    let gap = gap.max(0.5);
    let mut children = Vec::new();
    let mut x = x0;
    while x < x1 - 0.01 {
        let end = (x + dash).min(x1);
        if end - x > 0.05 {
            children.push((
                0.0,
                Draw::Line {
                    a: Pos2::new(x, y),
                    b: Pos2::new(end, y),
                    width,
                },
            ));
        }
        x = end + gap;
    }
    Draw::Group(children)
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
            text,
            font_px,
            color: c,
        } => {
            let galley = painter.layout_no_wrap(text.clone(), FontId::proportional(*font_px), *c);
            painter.galley(origin + Vec2::new(*x, *y), galley, *c);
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
    let layout = layout_math(ctx, trimmed, display, style);
    let pad_y = layout.px * 0.14;
    Vec2::new(
        layout.b.width.max(1.0),
        (layout.b.height() + pad_y * 2.0).max(layout.px * 0.9),
    )
}

/// Measure math without painting. Returns (width, height).
pub fn math_size(ui: &Ui, src: &str, display: bool, style: &MathStyle) -> Vec2 {
    math_size_for(ui.ctx(), style, src, display)
}

const MATH_CACHE_ID: &str = "liltmd-render::math-layouts";
const MATH_CACHE_CAP: usize = 64;
const MATH_MAX_SRC_BYTES: usize = 16 * 1024;

#[derive(Clone, PartialEq, Eq, Hash)]
struct MathKey {
    src: String,
    display: bool,
    font_px_bits: u32,
    color: [u8; 4],
}

struct CachedMath {
    b: LBox,
    px: f32,
}

#[derive(Clone)]
struct MathCache {
    fonts: Option<FontProbe>,
    entries: LruCache<MathKey, Arc<CachedMath>>,
    #[cfg(test)]
    hits: usize,
    #[cfg(test)]
    misses: usize,
}

impl Default for MathCache {
    fn default() -> Self {
        Self {
            fonts: None,
            entries: LruCache::new(MATH_CACHE_CAP),
            #[cfg(test)]
            hits: 0,
            #[cfg(test)]
            misses: 0,
        }
    }
}

fn layout_math(
    ctx: &egui::Context,
    trimmed: &str,
    display: bool,
    style: &MathStyle,
) -> Arc<CachedMath> {
    let key = MathKey {
        src: trimmed.to_string(),
        display,
        font_px_bits: style.font_px.to_bits(),
        color: [
            style.color.r(),
            style.color.g(),
            style.color.b(),
            style.color.a(),
        ],
    };
    let probe = font_probe(ctx);
    let cached = with_cache::<MathCache, _>(ctx, MATH_CACHE_ID, |cache| {
        if cache.fonts.as_ref() != Some(&probe) {
            cache.entries.clear();
            cache.fonts = Some(probe.clone());
        }
        let hit = cache.entries.get(&key).cloned();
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
    let layout = Arc::new(CachedMath { b, px });

    let insert_probe = font_probe(ctx);
    with_cache::<MathCache, _>(ctx, MATH_CACHE_ID, |cache| {
        if cache.fonts.as_ref() != Some(&insert_probe) {
            cache.entries.clear();
            cache.fonts = Some(insert_probe);
        }
        if key.src.len() <= MATH_MAX_SRC_BYTES {
            cache.entries.insert(key, layout.clone());
        }
    });
    layout
}

#[cfg(test)]
fn math_cache_stats(ctx: &egui::Context) -> (usize, usize, usize) {
    with_cache::<MathCache, _>(ctx, MATH_CACHE_ID, |cache| {
        (cache.hits, cache.misses, cache.entries.len())
    })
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
    let layout = layout_math(ui.ctx(), trimmed, display, style);
    let pad_y = layout.px * 0.14;
    let height = (layout.b.height() + pad_y * 2.0).max(layout.px * 0.9);
    let (rect, _response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    paint_math(ui.painter(), &layout.b, pad_y, rect, display, style);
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
    let layout = layout_math(ui.ctx(), trimmed, display, style);
    let pad_y = layout.px * 0.14;
    let height = (layout.b.height() + pad_y * 2.0).max(layout.px * 0.9);
    let width = layout.b.width.max(1.0);
    let available = ui.available_width();
    let alloc_w = if display && available.is_finite() && available > width {
        available
    } else {
        width
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(alloc_w, height), Sense::hover());
    paint_math(ui.painter(), &layout.b, pad_y, rect, display, style);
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
            text,
            font_px,
            color,
        } => {
            // Galley sizes are fixed; for the rare fit-to-width case we scale
            // the placement and keep the glyphs (they are small overflow risk
            // only for extremely wide formulas).
            Draw::Text {
                x: x * s,
                y: y * s,
                text: text.clone(),
                font_px: *font_px,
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

    fn collect_math_shapes(shape: &Shape, texts: &mut Vec<(Pos2, String)>, lines: &mut usize) {
        match shape {
            Shape::Vec(children) => {
                for child in children {
                    collect_math_shapes(child, texts, lines);
                }
            }
            Shape::Text(text) => texts.push((text.pos, text.galley.text().to_string())),
            Shape::LineSegment { .. } => *lines += 1,
            _ => {}
        }
    }

    fn rendered_math(src: &str, display: bool) -> (f32, Vec<(Pos2, String)>, usize) {
        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::default());
        let mut height = 0.0;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            height = show_math_in(ui, src, 500.0, display, &MathStyle::default());
        });
        let mut texts = Vec::new();
        let mut lines = 0;
        for clipped in &out.shapes {
            collect_math_shapes(&clipped.shape, &mut texts, &mut lines);
        }
        out.textures_delta.clear();
        (height, texts, lines)
    }

    fn measured_math(src: &str, display: bool) -> Vec2 {
        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::default());
        let mut size = Vec2::ZERO;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            size = math_size_for(ui.ctx(), &MathStyle::default(), src, display);
        });
        out.textures_delta.clear();
        size
    }

    fn has_text(texts: &[(Pos2, String)], needle: &str) -> bool {
        texts.iter().any(|(_, text)| text == needle)
    }

    fn joined_texts(texts: &[(Pos2, String)]) -> String {
        texts
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn text_pos(texts: &[(Pos2, String)], needle: &str) -> Pos2 {
        texts
            .iter()
            .find(|(_, text)| text == needle)
            .unwrap_or_else(|| panic!("missing rendered text {needle:?} in {texts:?}"))
            .0
    }

    #[test]
    fn renders_scripts_and_fractions() {
        let plain = measured_math("x", true);
        let frac = measured_math("\\frac{a}{b}", true);
        assert!(
            frac.y > plain.y,
            "fraction should be taller than plain text"
        );
        let scripted = measured_math("x_i^2", true);
        assert!(scripted.x > plain.x, "scripts should widen the base");

        let (_, texts, lines) = rendered_math("x_i^2 + \\frac{a}{b}", true);
        for label in ["x", "2", "i", "a", "b"] {
            assert!(has_text(&texts, label), "missing rendered text {label:?}");
        }
        assert!(lines >= 1, "fraction rule was not painted");
        let base = text_pos(&texts, "x");
        assert!(text_pos(&texts, "2").y < base.y, "superscript not raised");
        assert!(text_pos(&texts, "i").y > base.y, "subscript not lowered");
    }

    #[test]
    fn renders_roots_delimiters_and_matrices() {
        let plain = measured_math("x", true);
        let root = measured_math("\\sqrt{x}", true);
        assert!(
            root.x > plain.x && root.y > plain.y,
            "root should add extent"
        );
        let indexed = measured_math("\\sqrt[3]{x}", true);
        assert!(indexed.x > root.x, "root index should add width");

        let (_, texts, lines) = rendered_math("\\sqrt[3]{x} + \\left(\\frac{1}{x}\\right)", true);
        for label in ["3", "x", "1"] {
            assert!(has_text(&texts, label), "missing rendered text {label:?}");
        }
        assert!(lines >= 1, "delimited fraction rule was not painted");

        let (_, matrix, _) = rendered_math("\\begin{pmatrix}1&2\\\\3&4\\end{pmatrix}", true);
        for label in ["1", "2", "3", "4"] {
            assert!(has_text(&matrix, label), "missing matrix cell {label:?}");
        }
        let p1 = text_pos(&matrix, "1");
        let p2 = text_pos(&matrix, "2");
        let p3 = text_pos(&matrix, "3");
        let p4 = text_pos(&matrix, "4");
        assert!((p1.x - p3.x).abs() < 0.5, "column cells not aligned");
        assert!((p2.x - p4.x).abs() < 0.5, "column cells not aligned");
        assert!(p2.x > p1.x + 1.0, "matrix columns collapsed");
        assert!((p1.y - p2.y).abs() < 0.5, "row cells not aligned");
        assert!(p3.y > p1.y + 1.0, "matrix rows collapsed");
    }

    #[test]
    fn array_spec_alignment_and_rules_are_painted() {
        let left = rendered_math(
            "\\begin{array}{l} \\text{long} \\\\ \\text{x} \\end{array}",
            true,
        )
        .1;
        let right = rendered_math(
            "\\begin{array}{r} \\text{long} \\\\ \\text{x} \\end{array}",
            true,
        )
        .1;
        let left_long = text_pos(&left, "long");
        let left_short = text_pos(&left, "x");
        let right_long = text_pos(&right, "long");
        let right_short = text_pos(&right, "x");
        assert!(
            (left_short.x - left_long.x).abs() < 0.01,
            "left-aligned column did not align"
        );
        assert!(
            right_short.x > right_long.x + 0.5,
            "right-aligned column did not push short cell right"
        );

        let (_, texts, lines) = rendered_math(
            "\\begin{array}{|l|c|r|} a & bb & ccc \\\\ d & e & f \\end{array}",
            true,
        );
        for label in ["a", "b", "c", "d", "e", "f"] {
            assert!(has_text(&texts, label), "missing array cell {label:?}");
        }
        let count = |label: &str| texts.iter().filter(|(_, text)| text == label).count();
        assert_eq!(count("b"), 2, "second column cells missing");
        assert_eq!(count("c"), 3, "third column cells missing");
        assert!(lines >= 4, "vertical array rules were not painted");
    }

    #[test]
    fn matrix_rules_are_painted_and_unsupported_input_is_preserved() {
        let plain = rendered_math("\\begin{array}{l} a \\\\ b \\end{array}", true);
        assert_eq!(plain.2, 0, "plain array should not paint rules");

        let ruled = rendered_math(
            "\\begin{array}{|l|}\\hline a \\\\ \\hline b \\\\ \\hline \\end{array}",
            true,
        );
        assert!(ruled.2 >= 5, "expected vertical and horizontal rules");
        assert!(ruled.0 > plain.0, "rules should increase the array height");

        let dashed = rendered_math("\\begin{matrix} a \\\\ \\hdashline b \\end{matrix}", true);
        assert!(
            dashed.2 >= 2,
            "dashed horizontal rule should paint multiple segments"
        );

        let cline = rendered_math("\\begin{matrix} \\cline{2-3} a \\end{matrix}", true);
        assert!(cline.2 >= 1, "cline rule was not painted");
        assert!(has_text(&cline.1, "a"));

        let unknown = rendered_math("\\begin{foo} x + y \\end{foo}", true);
        let unknown_text = joined_texts(&unknown.1);
        assert!(
            unknown_text.contains("\\begin{foo}")
                && unknown_text.contains("x + y")
                && unknown_text.contains("\\end{foo}"),
            "unsupported environment should render raw source, got {unknown_text:?}"
        );

        let bad_spec = rendered_math("\\begin{array}{p{2cm}} a & b \\end{array}", true);
        let bad_text = joined_texts(&bad_spec.1);
        assert!(
            bad_text.contains("p{2cm}") && bad_text.contains("a & b"),
            "unsupported array spec should render raw source, got {bad_text:?}"
        );
    }

    #[test]
    fn renders_overset_and_underset() {
        let (_, texts, _) = rendered_math("\\overset{a}{=} + \\underset{b}{x}", true);
        let a = text_pos(&texts, "a");
        let eq = text_pos(&texts, "=");
        let b = text_pos(&texts, "b");
        let x = text_pos(&texts, "x");
        assert!(a.y < eq.y, "overset should sit above base");
        assert!(b.y > x.y, "underset should sit below base");
        assert!(measured_math("\\overset{a}{=}", true).y > measured_math("=", true).y);

        let (_, stackrel, _) = rendered_math("\\stackrel{def}{=}", true);
        let eq = text_pos(&stackrel, "=");
        for part in ["d", "e", "f"] {
            assert!(has_text(&stackrel, part), "missing stackrel text {part:?}");
            assert!(text_pos(&stackrel, part).y < eq.y, "stackrel not raised");
        }
    }

    #[test]
    fn renders_substack_in_scripts() {
        let (_, texts, _) = rendered_math("\\substack{i=1 \\\\ j=2}", true);
        let joined = joined_texts(&texts);
        for part in ["i", "1", "=", "j", "2"] {
            assert!(joined.contains(part), "missing substack text {part:?}");
        }
        let one = measured_math("a", false);
        let two = measured_math("\\substack{a \\\\ b}", false);
        assert!(two.y > one.y, "substack should stack lines");
        assert!(two.x > 0.0);

        let (_, complex, _) = rendered_math("\\sum_{\\substack{i=1 \\\\ j=2}} a_{ij}", true);
        let complex_text = joined_texts(&complex);
        for part in ["1", "2", "a"] {
            assert!(
                complex_text.contains(part),
                "missing nested substack text {part:?}"
            );
        }
    }

    #[test]
    fn unknown_commands_and_malformed_input_render_safely() {
        let (_, texts, _) = rendered_math("\\foo{x} + \\frac{", true);
        let joined = joined_texts(&texts);
        assert!(joined.contains("foo"), "unknown command should render raw");
        for src in ["\\frac{", "}", "x^^2", "\\left( x"] {
            let (height, _, _) = rendered_math(src, true);
            assert!(
                height.is_finite() && height > 0.0,
                "malformed input {src:?} did not allocate a finite height"
            );
        }
    }

    #[test]
    fn renders_common_constructs_with_visible_output() {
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
            let display = measured_math(src, true);
            let inline = measured_math(src, false);
            for size in [display, inline] {
                assert!(
                    size.x.is_finite() && size.x > 0.0 && size.y.is_finite() && size.y > 0.0,
                    "measure failed for {src}: {size:?}"
                );
            }
            let (height, texts, _) = rendered_math(src, true);
            assert!(
                height.is_finite() && height > 0.0,
                "render failed for {src}"
            );
            assert!(!texts.is_empty(), "no text painted for {src}");
        }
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
                assert!(r.rect.height() > 0.0);
                let r = show_math(ui, src, false, &style);
                assert!(r.rect.width().is_finite() && r.rect.height().is_finite());
                assert!(r.rect.height() > 0.0);
            }
        });
    }

    #[test]
    fn empty_input_preserves_line_height() {
        let style = MathStyle::default();
        let mut response_rect = Rect::NOTHING;
        let mut laid_out_height = 0.0;
        let mut measured = Vec2::ZERO;
        egui::__run_test_ui(|ui| {
            response_rect = show_math(ui, "", true, &style).rect;
            laid_out_height = show_math_in(ui, "   ", 200.0, false, &style);
            measured = math_size_for(ui.ctx(), &style, "", false);
        });
        assert_eq!(response_rect.width(), 0.0);
        assert_eq!(response_rect.height(), style.font_px);
        assert_eq!(laid_out_height, style.font_px);
        assert_eq!(measured, Vec2::new(0.0, style.font_px));
    }

    fn render_math_on(
        ctx: &egui::Context,
        src: &str,
        display: bool,
        style: &MathStyle,
    ) -> (f32, Vec<(Pos2, String)>) {
        let mut height = 0.0;
        let mut texts = Vec::new();
        let mut lines = 0;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            height = show_math_in(ui, src, 500.0, display, style);
        });
        for clipped in &out.shapes {
            collect_math_shapes(&clipped.shape, &mut texts, &mut lines);
        }
        out.textures_delta.clear();
        (height, texts)
    }

    fn altered_font_definitions() -> egui::FontDefinitions {
        let mut defs = egui::FontDefinitions::default();
        defs.families.insert(
            egui::FontFamily::Name("liltmd-test-font".into()),
            Vec::new(),
        );
        defs
    }

    #[test]
    fn math_cache_reuses_and_invalidates() {
        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::default());
        let style = MathStyle::default();
        let src = "\\frac{a}{b} + x_i^2";

        let (height_a, texts_a) = render_math_on(&ctx, src, true, &style);
        assert_eq!(math_cache_stats(&ctx), (0, 1, 1));

        let (height_b, texts_b) = render_math_on(&ctx, src, true, &style);
        assert_eq!(math_cache_stats(&ctx), (1, 1, 1));
        assert_eq!(height_a, height_b);
        assert_eq!(texts_a, texts_b);

        // A different source is a separate entry, not a stale reuse.
        let (_, other_texts) = render_math_on(&ctx, "x^2", true, &style);
        assert_eq!(math_cache_stats(&ctx), (1, 2, 2));
        assert!(has_text(&other_texts, "x"));

        // Style changes are part of the key.
        let mut color_style = style;
        color_style.color = Color32::from_rgb(10, 20, 30);
        let _ = render_math_on(&ctx, src, true, &color_style);
        assert_eq!(math_cache_stats(&ctx), (1, 3, 3));

        let mut size_style = style;
        size_style.font_px += 6.0;
        let (height_big, _) = render_math_on(&ctx, src, true, &size_style);
        assert_eq!(math_cache_stats(&ctx), (1, 4, 4));
        assert!(height_big > height_a, "font size change should reflow");

        // Replacing font definitions invalidates every cached layout.
        ctx.set_fonts(altered_font_definitions());
        let (height_changed, texts_changed) = render_math_on(&ctx, src, true, &style);
        assert_eq!(math_cache_stats(&ctx), (1, 5, 1));
        assert!(height_changed.is_finite() && height_changed > 0.0);
        assert!(has_text(&texts_changed, "a"));

        let _ = render_math_on(&ctx, src, true, &style);
        assert_eq!(math_cache_stats(&ctx), (2, 5, 1));
    }

    #[test]
    fn math_cache_is_bounded() {
        let ctx = egui::Context::default();
        ctx.set_fonts(egui::FontDefinitions::default());
        let style = MathStyle::default();
        let total = MATH_CACHE_CAP + 8;
        let mut out = ctx.run_ui(Default::default(), |ui| {
            for i in 0..total {
                let src = format!("x_{{{i}}}");
                let _ = math_size_for(ui.ctx(), &style, &src, true);
            }
        });
        out.textures_delta.clear();
        let (hits, misses, len) = math_cache_stats(&ctx);
        assert_eq!((hits, misses, len), (0, total, MATH_CACHE_CAP));
    }
}
