//! Shared native rich-text rendering used by both the Visual editor (read
//! mode for unedited blocks) and the Preview pane. Built on the source-
//! preserving block model and our bundled typefaces, so bold, italic, code,
//! tables, math and diagrams follow the LiltMD design system exactly.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontFamily, FontId, Pos2, Rect, Sense, Stroke,
    StrokeKind, TextFormat, Ui, Vec2,
};
use liltmd_core::highlight::{CodeHighlighter, HighlightedLine, TokenKind};
use liltmd_core::markdown::{Alignment, Block, BlockKind, CodeBlock, ParsedDoc, TableBlock};
use liltmd_render::math::{show_math_in, MathStyle};
use liltmd_render::mermaid::{show_mermaid, MermaidStyle};

use crate::fonts;
use crate::theme::{Theme, TypographySettings};
use crate::widgets;

pub(crate) mod links;
pub(crate) mod table;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    Preview,
    Visual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseKind {
    Document,
    Mono,
}

#[derive(Debug, Clone)]
pub struct InlineBase {
    pub kind: BaseKind,
    pub size: f32,
    pub color: Color32,
    pub bold: bool,
    pub italic: bool,
    /// Multiplier applied to the size to obtain row height.
    pub line_height: f32,
}

impl InlineBase {
    pub fn body(theme: &Theme, typo: &TypographySettings, quote: bool) -> Self {
        Self {
            kind: BaseKind::Document,
            size: typo.doc_font_size,
            color: if quote {
                theme.palette.text_secondary
            } else {
                theme.palette.text_primary
            },
            bold: false,
            italic: false,
            line_height: match typo.density {
                0 => 1.42,
                2 => 1.62,
                _ => 1.52,
            },
        }
    }

    pub fn heading(theme: &Theme, typo: &TypographySettings, level: u8) -> Self {
        Self {
            kind: BaseKind::Document,
            size: typo.heading_size(level),
            color: theme.palette.text_primary,
            bold: true,
            italic: false,
            line_height: if level <= 1 { 1.18 } else { 1.24 },
        }
    }
}

#[derive(Clone)]
struct RStyle {
    kind: BaseKind,
    size: f32,
    color: Color32,
    bold: bool,
    italic: bool,
    strike: bool,
    underline: bool,
    background: Color32,
    /// Marker style (dimmed Markdown syntax).
    marker: bool,
    line_height: f32,
}

impl RStyle {
    fn from_base(b: &InlineBase) -> Self {
        Self {
            kind: b.kind,
            size: b.size,
            color: b.color,
            bold: b.bold,
            italic: b.italic,
            strike: false,
            underline: false,
            background: Color32::TRANSPARENT,
            marker: false,
            line_height: b.line_height,
        }
    }
}

struct Run {
    range: Range<usize>,
    style: RStyle,
}

fn set_style(runs: &mut Vec<Run>, range: Range<usize>, mutate: impl Fn(&mut RStyle)) {
    if range.start >= range.end {
        return;
    }
    let mut out = Vec::with_capacity(runs.len() + 4);
    for run in runs.drain(..) {
        if run.range.end <= range.start || run.range.start >= range.end {
            out.push(run);
            continue;
        }
        if run.range.start < range.start {
            let mut st = run.style.clone();
            let _ = &mut st;
            out.push(Run {
                range: run.range.start..range.start,
                style: run.style.clone(),
            });
        }
        let overlap = run.range.start.max(range.start)..run.range.end.min(range.end);
        let mut st = run.style.clone();
        mutate(&mut st);
        out.push(Run {
            range: overlap,
            style: st,
        });
        if run.range.end > range.end {
            out.push(Run {
                range: range.end..run.range.end,
                style: run.style.clone(),
            });
        }
    }
    out.sort_by_key(|r| r.range.start);
    *runs = out;
}

fn family_for(typo: &TypographySettings, kind: BaseKind, bold: bool, italic: bool) -> FontFamily {
    match kind {
        BaseKind::Document => match (bold, italic) {
            (true, true) => typo.body_bold_italic_family(),
            (true, false) => typo.body_bold_family(),
            (false, true) => typo.body_italic_family(),
            (false, false) if typo.doc_font == crate::theme::DocFont::Mono => {
                typo.body_medium_family()
            }
            (false, false) => typo.body_family(),
        },
        BaseKind::Mono => match (bold, italic) {
            (true, _) => fonts::family(fonts::MONO_BOLD),
            (false, true) => fonts::family(fonts::MONO_ITALIC),
            (false, false) => fonts::family(fonts::MONO_MEDIUM),
        },
    }
}

/// Convert common LaTeX fragments to readable Unicode for inline math in
/// places where full typesetting is not available (e.g. inside text runs).
pub fn latex_to_unicode(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_alphabetic() {
                j += 1;
            }
            if j == i + 1 {
                // Escaped single character or spacing command.
                if j < chars.len() {
                    match chars[j] {
                        ',' | ';' | ':' | ' ' | '!' => out.push(' '),
                        '\\' => out.push('\n'),
                        other => out.push(other),
                    }
                    i = j + 1;
                    continue;
                }
                i = j;
                continue;
            }
            let cmd: String = chars[i + 1..j].iter().collect();
            i = j;
            let mapped: Option<&str> = match cmd.as_str() {
                "alpha" => Some("α"),
                "beta" => Some("β"),
                "gamma" => Some("γ"),
                "delta" => Some("δ"),
                "epsilon" => Some("ε"),
                "varepsilon" => Some("ε"),
                "zeta" => Some("ζ"),
                "eta" => Some("η"),
                "theta" => Some("θ"),
                "iota" => Some("ι"),
                "kappa" => Some("κ"),
                "lambda" => Some("λ"),
                "mu" => Some("μ"),
                "nu" => Some("ν"),
                "xi" => Some("ξ"),
                "pi" => Some("π"),
                "rho" => Some("ρ"),
                "sigma" => Some("σ"),
                "tau" => Some("τ"),
                "upsilon" => Some("υ"),
                "phi" => Some("φ"),
                "varphi" => Some("φ"),
                "chi" => Some("χ"),
                "psi" => Some("ψ"),
                "omega" => Some("ω"),
                "Gamma" => Some("Γ"),
                "Delta" => Some("Δ"),
                "Theta" => Some("Θ"),
                "Lambda" => Some("Λ"),
                "Xi" => Some("Ξ"),
                "Pi" => Some("Π"),
                "Sigma" => Some("Σ"),
                "Phi" => Some("Φ"),
                "Psi" => Some("Ψ"),
                "Omega" => Some("Ω"),
                "times" => Some("×"),
                "cdot" => Some("·"),
                "div" => Some("÷"),
                "pm" => Some("±"),
                "mp" => Some("∓"),
                "le" | "leq" => Some("≤"),
                "ge" | "geq" => Some("≥"),
                "ne" | "neq" => Some("≠"),
                "approx" => Some("≈"),
                "equiv" => Some("≡"),
                "sim" => Some("∼"),
                "propto" => Some("∝"),
                "in" => Some("∈"),
                "notin" => Some("∉"),
                "subset" => Some("⊂"),
                "subseteq" => Some("⊆"),
                "supset" => Some("⊃"),
                "supseteq" => Some("⊇"),
                "cup" => Some("∪"),
                "cap" => Some("∩"),
                "forall" => Some("∀"),
                "exists" => Some("∃"),
                "to" | "rightarrow" => Some("→"),
                "leftarrow" => Some("←"),
                "leftrightarrow" => Some("↔"),
                "Rightarrow" => Some("⇒"),
                "Leftarrow" => Some("⇐"),
                "Leftrightarrow" => Some("⇔"),
                "mapsto" => Some("↦"),
                "infty" => Some("∞"),
                "partial" => Some("∂"),
                "nabla" => Some("∇"),
                "emptyset" | "varnothing" => Some("∅"),
                "ldots" | "dots" => Some("…"),
                "cdots" => Some("⋯"),
                "prime" => Some("′"),
                "angle" => Some("∠"),
                "perp" => Some("⊥"),
                "parallel" => Some("∥"),
                "deg" => Some("°"),
                "circ" => Some("∘"),
                "sum" => Some("∑"),
                "prod" => Some("∏"),
                "int" => Some("∫"),
                "oint" => Some("∮"),
                "sqrt" => Some("√"),
                "sin" => Some("sin"),
                "cos" => Some("cos"),
                "tan" => Some("tan"),
                "log" => Some("log"),
                "ln" => Some("ln"),
                "exp" => Some("exp"),
                "lim" => Some("lim"),
                "max" => Some("max"),
                "min" => Some("min"),
                "det" => Some("det"),
                "gcd" => Some("gcd"),
                "text" | "mathrm" => Some(""),
                "left" | "right" | "big" | "Big" | "displaystyle" => Some(""),
                "quad" => Some("  "),
                "qquad" => Some("    "),
                "frac" | "dfrac" | "tfrac" => Some(""),
                _ => None,
            };
            match mapped {
                Some(m) => out.push_str(m),
                None => {
                    out.push('\\');
                    out.push_str(&cmd);
                }
            }
            continue;
        }
        match c {
            '^' => {
                // Superscript: consume next char or {group}.
                let mut j = i + 1;
                let token: String;
                if j < chars.len() && chars[j] == '{' {
                    let mut depth = 0;
                    let start = j + 1;
                    while j < chars.len() {
                        if chars[j] == '{' {
                            depth += 1;
                        } else if chars[j] == '}' {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        j += 1;
                    }
                    token = chars[start..j.min(chars.len())].iter().collect();
                    j = (j + 1).min(chars.len());
                } else if j < chars.len() {
                    token = chars[j].to_string();
                    j += 1;
                } else {
                    token = String::new();
                }
                for ch in token.chars() {
                    out.push(superscript_char(ch).unwrap_or(ch));
                }
                i = j;
                continue;
            }
            '_' => {
                let mut j = i + 1;
                let token: String;
                if j < chars.len() && chars[j] == '{' {
                    let mut depth = 0;
                    let start = j + 1;
                    while j < chars.len() {
                        if chars[j] == '{' {
                            depth += 1;
                        } else if chars[j] == '}' {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        j += 1;
                    }
                    token = chars[start..j.min(chars.len())].iter().collect();
                    j = (j + 1).min(chars.len());
                } else if j < chars.len() {
                    token = chars[j].to_string();
                    j += 1;
                } else {
                    token = String::new();
                }
                for ch in token.chars() {
                    out.push(subscript_char(ch).unwrap_or(ch));
                }
                i = j;
                continue;
            }
            '{' | '}' => {
                i += 1;
                continue;
            }
            '&' => {
                out.push(' ');
                i += 1;
                continue;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    out
}

fn superscript_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '⁰',
        '1' => '¹',
        '2' => '²',
        '3' => '³',
        '4' => '⁴',
        '5' => '⁵',
        '6' => '⁶',
        '7' => '⁷',
        '8' => '⁸',
        '9' => '⁹',
        '+' => '⁺',
        '-' => '⁻',
        '=' => '⁼',
        '(' => '⁽',
        ')' => '⁾',
        'n' => 'ⁿ',
        'i' => 'ⁱ',
        _ => return None,
    })
}

fn subscript_char(c: char) -> Option<char> {
    Some(match c {
        '0' => '₀',
        '1' => '₁',
        '2' => '₂',
        '3' => '₃',
        '4' => '₄',
        '5' => '₅',
        '6' => '₆',
        '7' => '₇',
        '8' => '₈',
        '9' => '₉',
        '+' => '₊',
        '-' => '₋',
        '=' => '₌',
        '(' => '₍',
        ')' => '₎',
        'a' => 'ₐ',
        'e' => 'ₑ',
        'i' => 'ᵢ',
        'n' => 'ₙ',
        'x' => 'ₓ',
        _ => return None,
    })
}

/// Search matches for the active document, plus which one is the active match.
/// Matches are UTF-8 byte ranges in the source text, sorted and non-overlapping.
/// Views only paint them when [`SearchHighlights::is_current`] confirms they
/// belong to the document revision they are rendering; individual ranges are
/// still validated against the text before use so stale state can never panic.
#[derive(Clone, Copy, Debug)]
pub struct SearchHighlights<'a> {
    pub matches: &'a [Range<usize>],
    pub active: Option<usize>,
    pub doc_id: Option<u64>,
    pub revision: u64,
}

impl<'a> SearchHighlights<'a> {
    pub fn new(
        matches: &'a [Range<usize>],
        active: usize,
        doc_id: Option<u64>,
        revision: u64,
    ) -> Self {
        let active = if matches.is_empty() || active >= matches.len() {
            None
        } else {
            Some(active)
        };
        Self {
            matches,
            active,
            doc_id,
            revision,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.matches.is_empty()
    }

    pub fn is_current(&self, doc_id: u64, revision: u64) -> bool {
        self.doc_id == Some(doc_id) && self.revision == revision
    }
}

/// Split `range` into contiguous pieces tagged with `Some(active)` when they
/// are covered by a search match, or `None` otherwise. Hidden Markdown markers
/// are never passed to this function (they are not in the job text), so a
/// match spanning formatting only paints its visible characters. Ranges that
/// are out of bounds, empty, unsorted/overlapping or not on UTF-8 character
/// boundaries are ignored.
fn marked_pieces(
    text: &str,
    range: Range<usize>,
    marks: Option<&SearchHighlights<'_>>,
) -> Vec<(Range<usize>, Option<bool>)> {
    let start = range.start.min(text.len());
    let end = range.end.min(text.len()).max(start);
    if start >= end || !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return Vec::new();
    }
    let mut pieces = Vec::new();
    let mut cursor = start;
    if let Some(ms) = marks {
        if !ms.matches.is_empty() {
            let first = ms.matches.partition_point(|m| m.end <= start);
            for (idx, m) in ms.matches.iter().enumerate().skip(first) {
                if m.start >= end {
                    break;
                }
                if m.start >= m.end
                    || m.end <= cursor
                    || m.end > text.len()
                    || !text.is_char_boundary(m.start)
                    || !text.is_char_boundary(m.end)
                {
                    continue;
                }
                let s = m.start.max(start).max(cursor);
                let e = m.end.min(end);
                if e <= s {
                    continue;
                }
                if s > cursor {
                    pieces.push((cursor..s, None));
                }
                let active = ms.active == Some(idx);
                pieces.push((s..e, Some(active)));
                cursor = e;
                if cursor >= end {
                    break;
                }
            }
        }
    }
    if cursor < end {
        pieces.push((cursor..end, None));
    }
    pieces
}

/// Whether any visible text in `range` is covered by a search match; active
/// beats ordinary match when a substituted span straddles both.
fn mark_for_range(
    text: &str,
    marks: Option<&SearchHighlights<'_>>,
    range: &Range<usize>,
) -> Option<bool> {
    let ms = marks?;
    if range.start >= range.end || range.end > text.len() {
        return None;
    }
    if !text.is_char_boundary(range.start) || !text.is_char_boundary(range.end) {
        return None;
    }
    let first = ms.matches.partition_point(|m| m.end <= range.start);
    let mut found = None;
    for (idx, m) in ms.matches.iter().enumerate().skip(first) {
        if m.start >= range.end {
            break;
        }
        if m.start >= m.end
            || m.end > text.len()
            || !text.is_char_boundary(m.start)
            || !text.is_char_boundary(m.end)
        {
            continue;
        }
        if m.start < range.end && m.end > range.start {
            if ms.active == Some(idx) {
                return Some(true);
            }
            found = Some(false);
        }
    }
    found
}

fn apply_mark_format(fmt: &mut TextFormat, theme: &Theme, mark: Option<bool>) {
    match mark {
        Some(true) => {
            let p = &theme.palette;
            fmt.background = p.accent;
            fmt.color = p.text_on_accent;
            fmt.background_stroke = Stroke::NONE;
            if fmt.underline != Stroke::NONE {
                fmt.underline.color = p.text_on_accent;
            }
            if fmt.strikethrough != Stroke::NONE {
                fmt.strikethrough.color = p.text_on_accent;
            }
        }
        Some(false) => {
            fmt.background = theme.palette.mark_bg;
            fmt.background_stroke = Stroke::NONE;
        }
        None => {}
    }
}

fn text_format_for(
    typo: &TypographySettings,
    theme: &Theme,
    style: &RStyle,
    mark: Option<bool>,
) -> TextFormat {
    let family = family_for(typo, style.kind, style.bold, style.italic);
    let size = style.size.max(6.0);
    let mut fmt = TextFormat {
        font_id: FontId::new(size, family),
        color: style.color,
        background: style.background,
        underline: if style.underline {
            Stroke::new(1.0, style.color)
        } else {
            Stroke::NONE
        },
        strikethrough: if style.strike {
            Stroke::new(1.0, style.color)
        } else {
            Stroke::NONE
        },
        line_height: Some(size * style.line_height),
        ..Default::default()
    };
    apply_mark_format(&mut fmt, theme, mark);
    fmt
}

/// Build a `LayoutJob` for inline Markdown content with real bold/italic
/// faces, hidden or dimmed syntax markers, code backgrounds, links, math and
/// images rendered as labelled chips.
pub fn inline_job(
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
) -> egui::text::LayoutJob {
    inline_job_impl(
        text,
        content,
        theme,
        typo,
        base,
        wrap_width,
        hide_markers,
        None,
        None,
        None,
    )
}

/// Like [`inline_job`], and also returns a map from each visible character
/// index (in the resulting job text) to the absolute byte range in `text` it
/// came from. Hidden markers take no slot; characters substituted for inline
/// math map to the entire math span. Used to translate a click in the
/// rendered text into a caret position in the editable buffer.
pub fn inline_job_mapped(
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
) -> (egui::text::LayoutJob, Vec<Range<usize>>) {
    let mut map = Vec::new();
    let job = inline_job_impl(
        text,
        content,
        theme,
        typo,
        base,
        wrap_width,
        hide_markers,
        Some(&mut map),
        None,
        None,
    );
    (job, map)
}

fn inline_job_with_marks(
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
    marks: Option<&SearchHighlights<'_>>,
) -> egui::text::LayoutJob {
    inline_job_impl(
        text,
        content,
        theme,
        typo,
        base,
        wrap_width,
        hide_markers,
        None,
        marks,
        None,
    )
}

fn inline_job_with_marks_and_links(
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
    marks: Option<&SearchHighlights<'_>>,
) -> (egui::text::LayoutJob, Vec<links::InlineLink>) {
    let mut out = Vec::new();
    let job = inline_job_impl(
        text,
        content,
        theme,
        typo,
        base,
        wrap_width,
        hide_markers,
        None,
        marks,
        Some(&mut out),
    );
    (job, out)
}

struct LinkSpec {
    label: Range<usize>,
    dest: String,
    title: String,
    chars: Vec<Range<usize>>,
}

impl LinkSpec {
    fn push_chars(&mut self, range: Range<usize>) {
        if range.start >= range.end {
            return;
        }
        if let Some(last) = self.chars.last_mut() {
            if range.start <= last.end {
                last.end = last.end.max(range.end);
                return;
            }
        }
        self.chars.push(range);
    }

    fn add_source_piece(&mut self, text: &str, piece: &Range<usize>, job_start: usize) {
        let start = piece.start.max(self.label.start);
        let end = piece.end.min(self.label.end);
        if start >= end {
            return;
        }
        let offset = text
            .get(piece.start..start)
            .map_or(0, |s| s.chars().count());
        let len = text.get(start..end).map_or(0, |s| s.chars().count());
        self.push_chars(job_start + offset..job_start + offset + len);
    }

    fn add_substitution(&mut self, source: &Range<usize>, job_start: usize, job_len: usize) {
        if source.start < self.label.end && source.end > self.label.start {
            self.push_chars(job_start..job_start + job_len);
        }
    }
}

fn append_source_piece(
    job: &mut egui::text::LayoutJob,
    link_specs: &mut [LinkSpec],
    job_chars: &mut usize,
    text: &str,
    source: Range<usize>,
    fmt: TextFormat,
) {
    if source.start >= source.end {
        return;
    }
    let Some(s) = text.get(source.clone()) else {
        return;
    };
    let start = *job_chars;
    job.append(s, 0.0, fmt);
    let len = s.chars().count();
    for spec in link_specs.iter_mut() {
        spec.add_source_piece(text, &source, start);
    }
    *job_chars += len;
}

fn append_substitution(
    job: &mut egui::text::LayoutJob,
    link_specs: &mut [LinkSpec],
    job_chars: &mut usize,
    source: &Range<usize>,
    s: &str,
    fmt: TextFormat,
) {
    if s.is_empty() {
        return;
    }
    let start = *job_chars;
    job.append(s, 0.0, fmt);
    let len = s.chars().count();
    for spec in link_specs.iter_mut() {
        spec.add_substitution(source, start, len);
    }
    *job_chars += len;
}

#[allow(clippy::too_many_arguments)]
fn inline_job_impl(
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
    mut map: Option<&mut Vec<Range<usize>>>,
    marks: Option<&SearchHighlights<'_>>,
    links_out: Option<&mut Vec<links::InlineLink>>,
) -> egui::text::LayoutJob {
    let p = &theme.palette;
    let start = content.start.min(text.len());
    let end = content.end.min(text.len()).max(start);
    if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return egui::text::LayoutJob::default();
    }
    let base_style = RStyle::from_base(base);
    let mut runs = vec![Run {
        range: start..end,
        style: base_style.clone(),
    }];
    let mut hidden: Vec<Range<usize>> = Vec::new();
    let marker_style = |st: &mut RStyle| {
        st.color = p.text_tertiary;
        st.bold = false;
        st.italic = false;
        st.strike = false;
        st.underline = false;
        st.background = Color32::TRANSPARENT;
        st.marker = true;
    };

    let spans = liltmd_core::inline::parse_inlines(text, &(start..end));
    let collect_links = links_out.is_some();
    let mut link_specs: Vec<LinkSpec> = Vec::new();
    for span in &spans {
        use liltmd_core::inline::InlineKind as K;
        let r = span.range.clone();
        if r.start >= r.end || r.end > end {
            continue;
        }
        let raw = &text[r.clone()];
        match &span.kind {
            K::Strong => {
                let d = if raw.starts_with("**") || raw.starts_with("__") {
                    2
                } else {
                    0
                };
                if d > 0 && raw.len() > 2 * d {
                    let m1 = r.start..r.start + d;
                    let m2 = r.end - d..r.end;
                    set_style(&mut runs, m1.clone(), marker_style);
                    set_style(&mut runs, m2.clone(), marker_style);
                    set_style(&mut runs, r.start + d..r.end - d, |st| st.bold = true);
                    if hide_markers {
                        hidden.push(m1);
                        hidden.push(m2);
                    }
                }
            }
            K::Emphasis => {
                let d = if raw.starts_with("**") || raw.starts_with("__") {
                    2
                } else {
                    1
                };
                if raw.len() > 2 * d {
                    let m1 = r.start..r.start + d;
                    let m2 = r.end - d..r.end;
                    set_style(&mut runs, m1.clone(), marker_style);
                    set_style(&mut runs, m2.clone(), marker_style);
                    set_style(&mut runs, r.start + d..r.end - d, |st| st.italic = true);
                    if hide_markers {
                        hidden.push(m1);
                        hidden.push(m2);
                    }
                }
            }
            K::Strikethrough => {
                if raw.len() > 4 {
                    let m1 = r.start..r.start + 2;
                    let m2 = r.end - 2..r.end;
                    set_style(&mut runs, m1.clone(), marker_style);
                    set_style(&mut runs, m2.clone(), marker_style);
                    set_style(&mut runs, r.start + 2..r.end - 2, |st| {
                        st.strike = true;
                        st.color = p.text_secondary;
                    });
                    if hide_markers {
                        hidden.push(m1);
                        hidden.push(m2);
                    }
                }
            }
            K::Code => {
                let ticks = raw
                    .chars()
                    .take_while(|c| *c == '`')
                    .count()
                    .min(raw.len() / 2);
                if ticks > 0 && r.end - r.start > 2 * ticks {
                    let m1 = r.start..r.start + ticks;
                    let m2 = r.end - ticks..r.end;
                    set_style(&mut runs, m1.clone(), |st| {
                        marker_style(st);
                        st.kind = BaseKind::Mono;
                    });
                    set_style(&mut runs, m2.clone(), |st| {
                        marker_style(st);
                        st.kind = BaseKind::Mono;
                    });
                    set_style(&mut runs, r.start + ticks..r.end - ticks, |st| {
                        st.kind = BaseKind::Mono;
                        st.color = theme.syntax.color(TokenKind::String);
                        st.background = p.code_bg;
                        st.size *= 0.88;
                    });
                    if hide_markers {
                        hidden.push(m1);
                        hidden.push(m2);
                    }
                }
            }
            K::Link { dest, title } => {
                if let Some(idx) = raw.find("](") {
                    let m1 = r.start..r.start + 1;
                    let text_end = r.start + idx;
                    let m2 = text_end..r.end;
                    set_style(&mut runs, m1.clone(), marker_style);
                    set_style(&mut runs, m2.clone(), marker_style);
                    if hide_markers {
                        hidden.push(m1);
                        hidden.push(m2);
                    }
                    if collect_links && !links::classify(dest).is_actionable() {
                        continue;
                    }
                    set_style(&mut runs, r.start + 1..text_end, |st| {
                        st.color = p.link;
                        st.underline = true;
                    });
                    if collect_links {
                        link_specs.push(LinkSpec {
                            label: r.start + 1..text_end,
                            dest: dest.clone(),
                            title: title.clone(),
                            chars: Vec::new(),
                        });
                    }
                }
            }
            K::Image { .. } => {
                if let Some(idx) = raw.find("](") {
                    let m1 = r.start..r.start + 2;
                    let alt_end = r.start + idx;
                    let m2 = alt_end..r.end;
                    set_style(&mut runs, m1.clone(), marker_style);
                    set_style(&mut runs, m2.clone(), marker_style);
                    set_style(&mut runs, r.start + 2..alt_end, |st| {
                        st.color = p.accent_text;
                        st.italic = true;
                    });
                    if hide_markers {
                        hidden.push(m1);
                        hidden.push(m2);
                    }
                }
            }
            K::InlineMath | K::DisplayMath => {
                let d = if raw.starts_with("$$") { 2 } else { 1 };
                if raw.len() > 2 * d {
                    let m1 = r.start..r.start + d;
                    let m2 = r.end - d..r.end;
                    set_style(&mut runs, m1.clone(), marker_style);
                    set_style(&mut runs, m2.clone(), marker_style);
                    set_style(&mut runs, r.start + d..r.end - d, |st| {
                        st.italic = true;
                        st.color = p.text_primary;
                    });
                    if hide_markers {
                        hidden.push(m1);
                        hidden.push(m2);
                    }
                }
            }
            K::FootnoteRef(_) => {
                set_style(&mut runs, r.clone(), |st| {
                    st.color = p.accent_text;
                    st.size *= 0.72;
                    st.bold = true;
                });
            }
            K::Html => {
                set_style(&mut runs, r.clone(), |st| {
                    st.kind = BaseKind::Mono;
                    st.color = p.text_tertiary;
                    st.size *= 0.9;
                });
            }
            K::Text | K::SoftBreak | K::HardBreak => {}
        }
    }

    // Merge hidden ranges and build the job, skipping hidden bytes and
    // substituting Unicode for inline math content.
    hidden.sort_by_key(|h| h.start);
    let mut merged_hidden: Vec<Range<usize>> = Vec::new();
    for h in hidden {
        if let Some(last) = merged_hidden.last_mut() {
            if h.start <= last.end {
                last.end = last.end.max(h.end);
                continue;
            }
        }
        merged_hidden.push(h);
    }
    let mut math_ranges: Vec<(Range<usize>, String)> = Vec::new();
    for span in &spans {
        if matches!(
            &span.kind,
            liltmd_core::inline::InlineKind::InlineMath
                | liltmd_core::inline::InlineKind::DisplayMath
        ) {
            let r = span.range.clone();
            let raw = &text[r.clone()];
            let d = if raw.starts_with("$$") { 2 } else { 1 };
            if raw.len() > 2 * d {
                math_ranges.push((
                    r.start + d..r.end - d,
                    latex_to_unicode(&raw[d..raw.len() - d]),
                ));
            }
        }
    }

    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let mut pos = start;
    let mut job_chars = 0usize;

    while pos < end {
        // Skip hidden ranges.
        if let Some(h) = merged_hidden.iter().find(|h| pos >= h.start && pos < h.end) {
            pos = h.end.min(end);
            continue;
        }
        // Find the run containing pos.
        let Some(run) = runs
            .iter()
            .find(|r| r.range.start <= pos && pos < r.range.end)
        else {
            break;
        };
        let mut seg_end = run.range.end.min(end);
        for h in &merged_hidden {
            if h.start > pos && h.start < seg_end {
                seg_end = h.start;
            }
        }
        // Inline math substitution inside this segment.
        if let Some((mr, uni)) = math_ranges
            .iter()
            .find(|(mr, _)| mr.start >= pos && mr.start < seg_end)
        {
            // Emit text before the math range in the current run style, then the unicode math.
            if mr.start > pos {
                if let Some(m) = map.as_deref_mut() {
                    for (off, ch) in text[pos..mr.start].char_indices() {
                        m.push(pos + off..pos + off + ch.len_utf8());
                    }
                }
                if marks.is_some() {
                    for (piece, mark) in marked_pieces(text, pos..mr.start, marks) {
                        let fmt = text_format_for(typo, theme, &run.style, mark);
                        append_source_piece(
                            &mut job,
                            &mut link_specs,
                            &mut job_chars,
                            text,
                            piece,
                            fmt,
                        );
                    }
                } else {
                    let fmt = text_format_for(typo, theme, &run.style, None);
                    append_source_piece(
                        &mut job,
                        &mut link_specs,
                        &mut job_chars,
                        text,
                        pos..mr.start,
                        fmt,
                    );
                }
            }
            let mut math_style = run.style.clone();
            math_style.italic = true;
            math_style.marker = false;
            math_style.kind = BaseKind::Document;
            if let Some(m) = map.as_deref_mut() {
                for _ in uni.chars() {
                    m.push(mr.clone());
                }
            }
            let math_mark = mark_for_range(text, marks, mr);
            let fmt = text_format_for(typo, theme, &math_style, math_mark);
            append_substitution(
                &mut job,
                &mut link_specs,
                &mut job_chars,
                mr,
                uni.as_str(),
                fmt,
            );
            pos = mr.end.min(end);
            continue;
        }
        if seg_end <= pos {
            pos += 1;
            continue;
        }
        if let Some(m) = map.as_deref_mut() {
            for (off, ch) in text[pos..seg_end].char_indices() {
                m.push(pos + off..pos + off + ch.len_utf8());
            }
        }
        if marks.is_some() {
            for (piece, mark) in marked_pieces(text, pos..seg_end, marks) {
                let fmt = text_format_for(typo, theme, &run.style, mark);
                append_source_piece(&mut job, &mut link_specs, &mut job_chars, text, piece, fmt);
            }
        } else {
            let fmt = text_format_for(typo, theme, &run.style, None);
            append_source_piece(
                &mut job,
                &mut link_specs,
                &mut job_chars,
                text,
                pos..seg_end,
                fmt,
            );
        }
        pos = seg_end;
    }
    if let Some(out) = links_out {
        out.extend(link_specs.into_iter().map(|spec| links::InlineLink {
            dest: spec.dest,
            title: spec.title,
            chars: spec.chars,
        }));
    }
    job
}

/// Build a plain inline galley for measuring / simple labels.
pub fn inline_galley(
    ui: &Ui,
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
) -> Arc<egui::Galley> {
    let job = inline_job(text, content, theme, typo, base, wrap_width, hide_markers);
    ui.fonts_mut(|f| f.layout_job(job))
}

#[allow(clippy::too_many_arguments)]
fn inline_galley_with_marks(
    ui: &Ui,
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
    marks: Option<&SearchHighlights<'_>>,
) -> Arc<egui::Galley> {
    let job = inline_job_with_marks(
        text,
        content,
        theme,
        typo,
        base,
        wrap_width,
        hide_markers,
        marks,
    );
    ui.fonts_mut(|f| f.layout_job(job))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn inline_galley_with_marks_and_links(
    ui: &Ui,
    text: &str,
    content: &Range<usize>,
    theme: &Theme,
    typo: &TypographySettings,
    base: &InlineBase,
    wrap_width: f32,
    hide_markers: bool,
    marks: Option<&SearchHighlights<'_>>,
) -> (Arc<egui::Galley>, Vec<links::InlineLink>) {
    let (job, links) = inline_job_with_marks_and_links(
        text,
        content,
        theme,
        typo,
        base,
        wrap_width,
        hide_markers,
        marks,
    );
    (ui.fonts_mut(|f| f.layout_job(job)), links)
}

/// Apply search highlights to a laid-out source-editor galley for only the
/// matches overlapping `visible`. The cached base galley is left untouched;
/// affected rows are cloned and get coloured quads inserted before their glyph
/// vertices (the same technique egui uses for text selection), so the marks
/// paint under the text without rebuilding the whole-document layout.
pub fn source_galley_with_highlights(
    base: &Arc<egui::Galley>,
    text: &str,
    marks: &SearchHighlights<'_>,
    visible: Range<usize>,
    theme: &Theme,
) -> Option<Arc<egui::Galley>> {
    if marks.is_empty() {
        return None;
    }
    let mut char_marks: Vec<(Range<usize>, bool)> = Vec::new();
    for (piece, mark) in marked_pieces(text, visible, Some(marks)) {
        if let Some(active) = mark {
            let start = byte_to_char_index(text, piece.start);
            let end = byte_to_char_index(text, piece.end);
            if start < end {
                char_marks.push((start..end, active));
            }
        }
    }
    if char_marks.is_empty() {
        return None;
    }
    let mut out = (**base).clone();
    let mut row_start = 0usize;
    let p = &theme.palette;
    for placed_row in &mut out.rows {
        let glyph_count = placed_row.row.glyphs.len();
        let ends_with_newline = placed_row.ends_with_newline;
        let row_end = row_start + glyph_count;
        let overlaps = glyph_count > 0
            && char_marks
                .iter()
                .any(|(r, _)| r.start < row_end && r.end > row_start);
        if overlaps {
            let row = Arc::make_mut(&mut placed_row.row);
            for (mark_range, active) in &char_marks {
                let s = mark_range.start.max(row_start).saturating_sub(row_start);
                let e = mark_range.end.min(row_end).saturating_sub(row_start);
                if s >= e {
                    continue;
                }
                let left = row_x_at(row, s);
                let right = row_x_at(row, e);
                if right <= left {
                    continue;
                }
                let height = row.size.y.max(1.0);
                let rect = Rect::from_min_max(Pos2::new(left, 0.0), Pos2::new(right, height));
                if *active {
                    recolor_row_glyphs(row, s..e, p.text_on_accent);
                    insert_row_bg(row, rect, p.accent);
                } else {
                    insert_row_bg(row, rect, p.mark_bg);
                }
            }
        }
        row_start = row_end + usize::from(ends_with_newline);
    }
    Some(Arc::new(out))
}

fn byte_to_char_index(text: &str, byte: usize) -> usize {
    let byte = liltmd_core::text::floor_char_boundary(text, byte.min(text.len()));
    if text.is_ascii() {
        byte
    } else {
        text[..byte].chars().count()
    }
}

fn row_x_at(row: &egui::epaint::text::Row, column: usize) -> f32 {
    row.glyphs.get(column).map_or(row.size.x, |g| g.pos.x)
}

fn recolor_row_glyphs(row: &mut egui::epaint::text::Row, local: Range<usize>, color: Color32) {
    if row.glyphs.is_empty() {
        return;
    }
    let last_end = row.visuals.glyph_vertex_range.end;
    let start = local.start.min(row.glyphs.len());
    let end = local.end.min(row.glyphs.len());
    let mut vertex_ranges = Vec::with_capacity(end.saturating_sub(start));
    for i in start..end {
        let v_start = row.glyphs[i].first_vertex as usize;
        let v_end = if i + 1 < row.glyphs.len() {
            row.glyphs[i + 1].first_vertex as usize
        } else {
            last_end
        };
        if v_start < v_end {
            vertex_ranges.push(v_start..v_end);
        }
    }
    for range in vertex_ranges {
        if let Some(vertices) = row.visuals.mesh.vertices.get_mut(range) {
            for vertex in vertices {
                vertex.color = color;
            }
        }
    }
}

fn insert_row_bg(row: &mut egui::epaint::text::Row, rect: Rect, color: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let mesh = &mut row.visuals.mesh;
    let glyph_index_start = row.visuals.glyph_index_start;
    let before = mesh.indices.len();
    if glyph_index_start > before {
        return;
    }
    mesh.add_colored_rect(rect, color);
    let after = mesh.indices.len();
    if after != before + 6 {
        return;
    }
    let new_indices = [
        mesh.indices[before],
        mesh.indices[before + 1],
        mesh.indices[before + 2],
        mesh.indices[before + 3],
        mesh.indices[before + 4],
        mesh.indices[before + 5],
    ];
    for i in (glyph_index_start..before).rev() {
        mesh.indices.swap(i, i + 6);
    }
    mesh.indices[glyph_index_start..glyph_index_start + 6].copy_from_slice(&new_indices);
    row.visuals.mesh_bounds = mesh.calc_bounds();
}

/// A clickable leaf target recorded while rendering (used by the Visual view
/// to open the inline editor at the clicked location).
#[derive(Clone)]
pub struct LeafHit {
    pub block: Block,
    pub rect: Rect,
    pub galley: Option<(Pos2, Arc<egui::Galley>, Range<usize>)>,
}

/// Events produced while rendering a block tree.
pub struct BlockOutput {
    pub rect: Rect,
    pub leaves: Vec<LeafHit>,
    pub task_toggles: Vec<Range<usize>>,
    pub open_links: Vec<String>,
    pub height: f32,
}

impl Default for BlockOutput {
    fn default() -> Self {
        Self {
            rect: Rect::ZERO,
            leaves: Vec::new(),
            task_toggles: Vec::new(),
            open_links: Vec::new(),
            height: 0.0,
        }
    }
}

impl BlockOutput {
    pub fn merge(&mut self, other: BlockOutput) {
        self.leaves.extend(other.leaves);
        self.task_toggles.extend(other.task_toggles);
        self.open_links.extend(other.open_links);
    }
}

/// Hook allowing the Visual view to substitute an inline editor for the leaf
/// block whose content starts at `content_start`.
pub trait LeafEditor {
    fn content_start(&self) -> usize;
    fn render(&mut self, ui: &mut Ui, block: &Block, content: &Range<usize>, width: f32) -> f32;
}

/// Replace edits in the same slot rather than retaining every typed version.
pub type CodeCache = HashMap<usize, CachedCode>;

#[derive(Clone, Debug)]
pub struct CachedCode {
    source: String,
    info: String,
    starts: Vec<usize>,
    highlighter: CodeHighlighter,
    checkpoint: Option<(usize, CodeHighlighter)>,
    lines: Vec<HighlightedLine>,
    generation: Arc<()>,
}

impl CachedCode {
    fn new(source: &str, info: &str) -> Self {
        let body = source.strip_suffix('\n').unwrap_or(source);
        let starts = std::iter::once(0)
            .chain(body.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self {
            source: source.to_owned(),
            info: info.to_owned(),
            starts,
            highlighter: CodeHighlighter::new(info),
            checkpoint: None,
            lines: Vec::new(),
            generation: Arc::new(()),
        }
    }

    fn extend_to(&mut self, count: usize) {
        let end = count.min(self.starts.len());
        if self.lines.len() >= end {
            return;
        }
        self.generation = Arc::new(());
        for i in self.lines.len()..end {
            if i > 0 && i % 64 == 0 {
                self.checkpoint = Some((i, self.highlighter.clone()));
            }
            let next = self.starts.get(i + 1).copied().unwrap_or(self.source.len());
            let raw = &self.source[self.starts[i]..next];
            self.lines
                .push(self.highlighter.line(raw.strip_suffix('\n').unwrap_or(raw)));
        }
    }

    pub fn spans(
        &self,
        range: Range<usize>,
    ) -> impl Iterator<Item = (Range<usize>, TokenKind)> + '_ {
        let first = self
            .starts
            .partition_point(|&b| b <= range.start)
            .saturating_sub(1);
        self.starts
            .iter()
            .zip(&self.lines)
            .skip(first)
            .take_while(move |(b, _)| **b < range.end)
            .flat_map(|(&start, line)| {
                line.iter().scan(start, |offset, span| {
                    let start = *offset;
                    *offset += span.text.len();
                    Some((start..*offset, span.kind))
                })
            })
    }
}

fn cached_code<'a>(
    cache: &'a mut CodeCache,
    slot: usize,
    source: &str,
    info: &str,
) -> &'a mut CachedCode {
    let entry = cache
        .entry(slot)
        .or_insert_with(|| CachedCode::new(source, info));
    if entry.source != source || entry.info != info {
        let mut next = CachedCode::new(source, info);
        // Keep only the most recent batch boundary. Reuse it for typing near
        // the end of a tall block only when all preceding bytes still match.
        if let Some((i, state)) = entry.checkpoint.take() {
            if entry.info == info && source.starts_with(&entry.source[..entry.starts[i]]) {
                entry.lines.truncate(i);
                next.lines = std::mem::take(&mut entry.lines);
                next.highlighter = state;
            }
        }
        *entry = next;
    }
    entry
}

pub fn source_code<'a>(
    cache: &'a mut CodeCache,
    text: &str,
    cb: &CodeBlock,
    end: usize,
) -> &'a CachedCode {
    let entry = cached_code(cache, cb.content.start, &text[cb.content.clone()], &cb.info);
    entry.extend_to(
        entry
            .starts
            .partition_point(|&b| b < end.saturating_sub(cb.content.start)),
    );
    entry
}

pub fn visible_code<'a>(
    ui: &Ui,
    cache: &'a mut CodeCache,
    slot: usize,
    source: &str,
    info: &str,
    line_height: f32,
) -> &'a CachedCode {
    let entry = cached_code(cache, slot, source, info);
    // Wrapped lines only increase height. Round down the row advance to allow
    // for pixel snapping and extend in batches rather than on every scroll tick.
    let depth = ui.clip_rect().bottom() - ui.cursor().min.y;
    let rows = (depth / (line_height - 1.0 / ui.pixels_per_point()).max(1.0)).ceil() as usize;
    entry.extend_to(rows.saturating_add(2).div_ceil(64).saturating_mul(64));
    entry
}

/// Fingerprint of everything that affects block heights (parsed model,
/// typography, document font and column width). Views clear their height
/// caches when this changes, so cached estimates stay valid while scrolling
/// and are discarded on a settings change.
pub fn layout_key(parsed_rev: u64, typo: &TypographySettings, col_width: f32) -> u64 {
    let mut buf = Vec::with_capacity(48);
    buf.extend_from_slice(&parsed_rev.to_le_bytes());
    buf.extend_from_slice(&typo.doc_font_size.to_bits().to_le_bytes());
    buf.extend_from_slice(&typo.reading_width.to_bits().to_le_bytes());
    buf.extend_from_slice(&[typo.density, typo.doc_font as u8]);
    buf.extend_from_slice(&col_width.to_bits().to_le_bytes());
    liltmd_core::text::fnv1a64(&buf)
}

/// Evict a code cache when it has grown beyond what a document's blocks need.
pub fn trim_code_cache(cache: &mut CodeCache, parsed_blocks: usize) {
    if cache.len() > 512 + parsed_blocks * 2 {
        cache.clear();
    }
}

/// Estimate display-math height before it has been rendered, using the
/// renderer's own box model so virtualized layouts reserve the right space and
/// scroll targets stay accurate.
pub fn estimate_math_height(ui: &Ui, src: &str, typo: &TypographySettings) -> f32 {
    let style = MathStyle {
        color: egui::Color32::WHITE,
        font_px: typo.doc_font_size * 1.12,
    };
    liltmd_render::math::math_size_for(ui.ctx(), &style, src.trim(), true).y + 30.0
}

/// Shared rendering context.
pub struct RenderCtx<'a> {
    pub selection: &'a mut crate::selection::SelectionSync,
    pub theme: &'a Theme,
    pub typo: &'a TypographySettings,
    pub mode: RenderMode,
    pub column_width: f32,
    pub code_cache: &'a mut CodeCache,
    pub quote: bool,
    /// Vertical gap applied by the caller between blocks.
    pub show_markers: bool,
}

impl RenderCtx<'_> {
    fn gap(&self) -> f32 {
        match self.typo.density {
            0 => 5.0,
            2 => 13.0,
            _ => 9.0,
        }
    }
}

fn mermaid_style(theme: &Theme, typo: &TypographySettings) -> MermaidStyle {
    let p = &theme.palette;
    MermaidStyle {
        text: p.text_primary,
        muted: p.text_tertiary,
        line: p.text_secondary,
        node_fill: p.bg_elevated,
        node_stroke: p.border_strong,
        accent: p.accent,
        error: p.danger,
        font_px: (typo.doc_font_size * 0.82).clamp(11.0, 16.0),
    }
}

fn math_style(theme: &Theme, typo: &TypographySettings) -> MathStyle {
    MathStyle {
        color: theme.palette.text_primary,
        font_px: typo.doc_font_size * 1.12,
    }
}

/// Render one block (and its children) into `ui` with width `width`.
pub fn render_block(ui: &mut Ui, ctx: &mut RenderCtx, text: &str, block: &Block) -> BlockOutput {
    render_block_inner(ui, ctx, text, block, &mut None, None)
}

/// Like [`render_block`], additionally painting the given search matches and
/// the active match with theme tokens.
pub fn render_block_with_marks(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    render_block_inner(ui, ctx, text, block, &mut None, marks)
}

/// Render one block, substituting `editor` for a leaf block if it matches.
pub fn render_block_with(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    editor: &mut dyn LeafEditor,
) -> BlockOutput {
    let mut opt: Option<&mut dyn LeafEditor> = Some(editor);
    render_block_inner(ui, ctx, text, block, &mut opt, None)
}

fn render_block_inner(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    editor: &mut Option<&mut dyn LeafEditor>,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let width = ctx.column_width.min(ui.available_width().max(120.0));
    match &block.kind {
        BlockKind::Paragraph { content } => {
            if let Some(ed) = editor.as_deref_mut() {
                if ed.content_start() == content.start {
                    let start = ui.cursor().min;
                    let h = ed.render(ui, block, content, width);
                    let end = ui.cursor().min;
                    let rect = Rect::from_min_max(
                        start,
                        Pos2::new(start.x + width, end.y.max(start.y + h)),
                    );
                    return BlockOutput {
                        rect,
                        height: end.y.max(start.y + h) - start.y,
                        ..Default::default()
                    };
                }
            }
            render_inline_block(
                ui,
                ctx,
                text,
                block,
                content,
                InlineBase::body(ctx.theme, ctx.typo, ctx.quote),
                width,
                marks,
            )
        }
        BlockKind::Heading { level, content, .. } => {
            if let Some(ed) = editor.as_deref_mut() {
                if ed.content_start() == content.start {
                    let start = ui.cursor().min;
                    let h = ed.render(ui, block, content, width);
                    let end = ui.cursor().min;
                    let rect = Rect::from_min_max(
                        start,
                        Pos2::new(start.x + width, end.y.max(start.y + h)),
                    );
                    return BlockOutput {
                        rect,
                        height: end.y.max(start.y + h) - start.y,
                        ..Default::default()
                    };
                }
            }
            render_inline_block(
                ui,
                ctx,
                text,
                block,
                content,
                InlineBase::heading(ctx.theme, ctx.typo, *level),
                width,
                marks,
            )
        }
        BlockKind::CodeBlock(cb) => {
            if cb.info.eq_ignore_ascii_case("mermaid") {
                render_mermaid(ui, ctx, text, block, cb, width)
            } else {
                render_code_card(
                    ui,
                    ctx,
                    text,
                    block,
                    cb,
                    width,
                    ctx.mode == RenderMode::Visual,
                    marks,
                )
            }
        }
        BlockKind::MathBlock { content, .. } => {
            render_math_block(ui, ctx, text, block, content, width)
        }
        BlockKind::BlockQuote { children } => {
            render_quote(ui, ctx, text, block, children, width, editor, marks)
        }
        BlockKind::List(list) => render_list(ui, ctx, text, block, list, width, editor, marks),
        BlockKind::Table(table) => render_table(ui, ctx, text, table, width, marks),
        BlockKind::ThematicBreak => {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
            ui.painter().line_segment(
                [
                    Pos2::new(rect.left(), rect.center().y),
                    Pos2::new(rect.right(), rect.center().y),
                ],
                Stroke::new(1.0, ctx.theme.palette.border_strong),
            );
            BlockOutput {
                rect,
                height: rect.height(),
                ..Default::default()
            }
        }
        BlockKind::HtmlBlock { content } => {
            render_raw_card(ui, ctx, text, block, content, width, "HTML", marks)
        }
        BlockKind::FootnoteDef {
            label, children, ..
        } => render_footnote_def(ui, ctx, text, block, label, children, width, editor, marks),
        BlockKind::FrontMatter(fm) => render_frontmatter(ui, ctx, text, block, fm, width, marks),
        BlockKind::Unknown { raw } => {
            render_raw_card(ui, ctx, text, block, raw, width, "Markdown", marks)
        }
    }
}

pub fn paint_mirror(
    ui: &Ui,
    galley: &mut Arc<egui::Galley>,
    selection: Option<Range<usize>>,
    content: &Range<usize>,
    map: impl FnOnce() -> Vec<Range<usize>>,
) {
    let Some(bytes) = selection.filter(|s| s.start < content.end && s.end > content.start) else {
        return;
    };
    let spans = map();
    let start = spans.partition_point(|s| s.end <= bytes.start);
    let end = spans.partition_point(|s| s.start < bytes.end);
    crate::selection::paint(galley, ui.visuals(), start..end);
}

enum CardText {
    Inline,
    Verbatim,
    Code,
}

#[allow(clippy::too_many_arguments)]
fn paint_card_text(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    painter: &egui::Painter,
    pos: Pos2,
    mut galley: Arc<egui::Galley>,
    color: egui::Color32,
    text: &str,
    content: &Range<usize>,
    kind: CardText,
    links: &[links::InlineLink],
) -> Option<String> {
    let map = || match kind {
        CardText::Inline => {
            let base = InlineBase::body(ctx.theme, ctx.typo, false);
            inline_job_mapped(
                text,
                content,
                ctx.theme,
                ctx.typo,
                &base,
                f32::INFINITY,
                true,
            )
            .1
        }
        CardText::Verbatim => text[content.clone()]
            .char_indices()
            .map(|(i, c)| content.start + i..content.start + i + c.len_utf8())
            .collect(),
        CardText::Code => {
            // build_code_job puts one newline between rows and pads empty rows
            // with a space that consumes no source bytes.
            let mut spans = Vec::new();
            let mut start = content.start;
            for raw in text[content.clone()].split_inclusive('\n') {
                let line = raw.strip_suffix('\n').unwrap_or(raw);
                let line = line.strip_suffix('\r').unwrap_or(line);
                if line.is_empty() {
                    spans.push(start..start);
                }
                spans.extend(
                    line.char_indices()
                        .map(|(i, c)| start + i..start + i + c.len_utf8()),
                );
                let end = start + raw.len();
                if end < content.end {
                    spans.push(start + line.len()..end);
                }
                start = end;
            }
            spans
        }
    };
    let pane = if ctx.mode == RenderMode::Preview {
        crate::workspace::Pane::Preview
    } else {
        crate::workspace::Pane::Visual
    };
    paint_mirror(ui, &mut galley, ctx.selection.mirror(pane), content, map);
    let mut clicked = None;
    if ctx.mode == RenderMode::Preview {
        let id = ui.next_auto_id();
        ui.skip_ahead_auto_ids(1);
        let rect = Rect::from_min_size(pos, galley.size()).expand(2.0);
        let response = ui.interact(
            rect.intersect(painter.clip_rect()),
            id,
            Sense::click_and_drag(),
        );
        ctx.selection.label(ui, &response, pos, &galley, map);
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            &response,
            pos,
            Arc::clone(&galley),
            color,
            Stroke::NONE,
        );
        clicked = links::interact(ui, &response, pos, &galley, links);
    } else {
        painter.galley(pos, galley, color);
    }
    clicked
}

fn render_inline_block(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    content: &Range<usize>,
    base: InlineBase,
    width: f32,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let preview = ctx.mode == RenderMode::Preview;
    let hide = preview || !ctx.show_markers;
    let (mut galley, links) = if preview {
        inline_galley_with_marks_and_links(
            ui, text, content, ctx.theme, ctx.typo, &base, width, hide, marks,
        )
    } else {
        (
            inline_galley_with_marks(
                ui, text, content, ctx.theme, ctx.typo, &base, width, hide, marks,
            ),
            Vec::new(),
        )
    };
    let map = || inline_job_mapped(text, content, ctx.theme, ctx.typo, &base, width, hide).1;
    let pane = if preview {
        crate::workspace::Pane::Preview
    } else {
        crate::workspace::Pane::Visual
    };
    paint_mirror(ui, &mut galley, ctx.selection.mirror(pane), content, map);
    let size = galley.size();
    let sense = if preview {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, size.y.max(4.0)), sense);
    let mut out = BlockOutput {
        rect,
        height: rect.height(),
        ..Default::default()
    };
    if preview {
        ctx.selection.label(ui, &response, rect.min, &galley, map);
        egui::text_selection::LabelSelectionState::label_text_selection(
            ui,
            &response,
            rect.min,
            Arc::clone(&galley),
            base.color,
            Stroke::NONE,
        );
        if let Some(dest) = links::interact(ui, &response, rect.min, &galley, &links) {
            out.open_links.push(dest);
        }
    } else {
        ui.painter()
            .with_clip_rect(rect.intersect(ui.clip_rect()))
            .galley(rect.min, galley.clone(), base.color);
        let _ = response.on_hover_cursor(CursorIcon::Text);
        out.leaves.push(LeafHit {
            block: block.clone(),
            rect,
            galley: Some((rect.min, galley, content.clone())),
        });
    }
    out
}

#[cfg(test)]
thread_local! {
    pub(crate) static CODE_JOBS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn build_code_job(
    text: &str,
    cb: &CodeBlock,
    lines: &[HighlightedLine],
    theme: &Theme,
    typo: &TypographySettings,
    inner_w: f32,
    marks: Option<&SearchHighlights<'_>>,
) -> egui::text::LayoutJob {
    #[cfg(test)]
    CODE_JOBS.set(CODE_JOBS.get() + 1);
    let p = theme.palette;
    let mono_size = (typo.doc_font_size * 0.86).clamp(11.5, 16.0);
    let line_height = mono_size * 1.58;
    let mono = fonts::mono();
    let format = |color: Color32, mark: Option<bool>| -> TextFormat {
        let mut fmt = TextFormat {
            font_id: FontId::new(mono_size, mono.clone()),
            color,
            line_height: Some(line_height),
            ..Default::default()
        };
        apply_mark_format(&mut fmt, theme, mark);
        fmt
    };
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = inner_w;
    let content_end = cb.content.end.min(text.len());
    let mut src_offset = cb.content.start.min(text.len());
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            job.append("\n", 0.0, format(p.text_primary, None));
        }
        if line.is_empty() {
            job.append(" ", 0.0, format(p.text_primary, None));
        } else {
            let mut col = 0usize;
            for span in line {
                let len = span.text.len();
                let color = theme.syntax.color(span.kind);
                if len > 0 {
                    let start = (src_offset + col).min(text.len());
                    let end = (start + len).min(text.len());
                    let matches_source = text.get(start..end) == Some(span.text.as_str());
                    if matches_source && marks.is_some() {
                        for (piece, mark) in marked_pieces(text, start..end, marks) {
                            job.append(&text[piece], 0.0, format(color, mark));
                        }
                    } else {
                        job.append(&span.text, 0.0, format(color, None));
                    }
                }
                col += len;
            }
        }
        let line_len: usize = line.iter().map(|s| s.text.len()).sum();
        src_offset = (src_offset + line_len).min(content_end);
        if src_offset < text.len() && text.as_bytes()[src_offset] == b'\r' {
            src_offset += 1;
        }
        if src_offset < text.len() && text.as_bytes()[src_offset] == b'\n' {
            src_offset += 1;
        }
    }
    // Keep wrapping, scroll height and selection identical before the tail is styled.
    if src_offset < content_end {
        let mut tail = String::with_capacity(content_end - src_offset);
        for raw in text[src_offset..content_end].split_terminator('\n') {
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            tail.push('\n');
            tail.push_str(if line.is_empty() { " " } else { line });
        }
        job.append(&tail, 0.0, format(p.text_primary, None));
    }
    job
}

struct CodeLayout {
    generation: Arc<()>,
    font_probe: Arc<egui::Galley>,
    syntax: crate::theme::SyntaxPalette,
    primary: Color32,
    galley: Arc<egui::Galley>,
}

#[allow(clippy::too_many_arguments)]
fn render_code_card(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    cb: &CodeBlock,
    width: f32,
    visual: bool,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let mono_size = (ctx.typo.doc_font_size * 0.86).clamp(11.5, 16.0);
    let line_height = mono_size * 1.58;
    let pad_x = 14.0;
    let pad_y = 12.0;
    let header_h = 26.0;

    let code = if marks.is_some_and(|m| !m.is_empty()) {
        source_code(ctx.code_cache, text, cb, cb.content.end)
    } else {
        visible_code(
            ui,
            ctx.code_cache,
            cb.content.start,
            &text[cb.content.clone()],
            &cb.info,
            line_height,
        )
    };
    let inner_w = (width - pad_x * 2.0).max(80.0);
    let layout = || {
        let job = build_code_job(text, cb, &code.lines, ctx.theme, ctx.typo, inner_w, marks);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let galley = if marks.is_some_and(|m| !m.is_empty()) {
        layout()
    } else {
        // egui's own cache hashes the entire styled job. Keep the finished
        // galley only across adjacent frames, with one slot per card and width.
        type Layouts = egui::cache::FramePublisher<(usize, u32), Arc<CodeLayout>>;
        let key = (cb.content.start, inner_w.to_bits());
        // egui invalidates all its galleys on an atlas reset. A tiny job in
        // the same font cache detects that reset, font size and DPI changes.
        let font_probe = ui.painter().layout_no_wrap(
            " ".into(),
            FontId::new(mono_size, fonts::mono()),
            p.text_primary,
        );
        let hit = ui.memory_mut(|m| m.caches.cache::<Layouts>().get(&key).cloned());
        let entry = hit
            .filter(|e| {
                Arc::ptr_eq(&e.generation, &code.generation)
                    && Arc::ptr_eq(&e.font_probe, &font_probe)
                    && e.syntax == ctx.theme.syntax
                    && e.primary == p.text_primary
            })
            .unwrap_or_else(|| {
                Arc::new(CodeLayout {
                    galley: layout(),
                    generation: Arc::clone(&code.generation),
                    font_probe,
                    syntax: ctx.theme.syntax,
                    primary: p.text_primary,
                })
            });
        let galley = Arc::clone(&entry.galley);
        ui.memory_mut(|m| m.caches.cache::<Layouts>().set(key, entry));
        galley
    };
    let content_h = galley.size().y.max(line_height);
    let card_h = header_h + content_h + pad_y * 2.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, card_h), Sense::click());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, ctx.theme.radius(6), p.code_bg);
    painter.rect_stroke(
        rect.shrink(0.5),
        ctx.theme.radius(6),
        Stroke::new(1.0, p.code_border),
        StrokeKind::Inside,
    );
    // Header
    let lang_label = if cb.info.is_empty() {
        "TEXT".to_string()
    } else {
        cb.info.to_uppercase()
    };
    painter.text(
        Pos2::new(rect.left() + pad_x, rect.top() + header_h / 2.0 + 2.0),
        Align2::LEFT_CENTER,
        lang_label,
        FontId::new(10.5, fonts::ui_semibold()),
        p.text_tertiary,
    );
    if !visual {
        // Copy button (interactive) in preview.
        let copy_rect = Rect::from_min_size(
            Pos2::new(rect.right() - pad_x - 54.0, rect.top() + 5.0),
            Vec2::new(54.0, 20.0),
        );
        let copy_resp = ui.interact(
            copy_rect,
            ui.id().with(("copy-code", block.range.start)),
            Sense::click(),
        );
        let hovered = copy_resp.hovered();
        if hovered {
            painter.rect_filled(copy_rect, ctx.theme.radius(4), p.bg_hover);
        }
        painter.text(
            Pos2::new(copy_rect.left() + 9.0, copy_rect.center().y),
            Align2::LEFT_CENTER,
            egui_phosphor::regular::COPY,
            widgets::phosphor(12.0),
            if hovered {
                p.text_primary
            } else {
                p.text_tertiary
            },
        );
        painter.text(
            Pos2::new(copy_rect.left() + 25.0, copy_rect.center().y),
            Align2::LEFT_CENTER,
            "Copy",
            FontId::new(11.0, fonts::ui_medium()),
            if hovered {
                p.text_primary
            } else {
                p.text_tertiary
            },
        );
        if copy_resp.clicked() {
            ui.ctx()
                .copy_text(text[cb.content.clone()].trim_end_matches('\n').to_string());
        }
        if hovered {
            copy_resp.on_hover_cursor(CursorIcon::PointingHand);
        }
    }
    painter.line_segment(
        [
            Pos2::new(rect.left() + 1.0, rect.top() + header_h + 1.0),
            Pos2::new(rect.right() - 1.0, rect.top() + header_h + 1.0),
        ],
        Stroke::new(1.0, p.code_border),
    );
    let origin = Pos2::new(rect.left() + pad_x, rect.top() + header_h + pad_y);
    let _ = paint_card_text(
        ui,
        ctx,
        &painter,
        origin,
        Arc::clone(&galley),
        p.text_primary,
        text,
        &cb.content,
        CardText::Code,
        &[],
    );

    let mut out = BlockOutput {
        rect,
        height: rect.height(),
        ..Default::default()
    };
    if visual {
        let _ = response.on_hover_cursor(CursorIcon::Text);
        out.leaves.push(LeafHit {
            block: block.clone(),
            rect,
            galley: Some((origin, galley, cb.content.clone())),
        });
    }
    out
}

fn render_mermaid(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    cb: &CodeBlock,
    width: f32,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let style = mermaid_style(ctx.theme, ctx.typo);
    let pad = 12.0;
    let header_h = 24.0;
    let (outer, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    let _ = outer;
    // Render into a frame card.
    let frame = egui::Frame::new()
        .fill(p.mermaid_bg)
        .stroke(Stroke::new(1.0, p.code_border))
        .corner_radius(ctx.theme.radius(6))
        .inner_margin(egui::Margin {
            left: pad as i8,
            right: pad as i8,
            top: (header_h + 4.0) as i8,
            bottom: pad as i8,
        });
    let inner = frame.show(ui, |ui| {
        ui.set_width((width - pad * 2.0).max(80.0));
        ui.vertical_centered(|ui| show_mermaid(ui, &text[cb.content.clone()], &style))
            .inner
    });
    let rect = inner.response.rect;
    // Header chip painted above the content.
    let label = "MERMAID";
    ui.painter().text(
        Pos2::new(rect.left() + pad + 2.0, rect.top() - 12.0),
        Align2::LEFT_CENTER,
        label,
        FontId::new(10.5, fonts::ui_semibold()),
        p.text_tertiary,
    );
    let mut out = BlockOutput {
        rect,
        height: rect.height() + ctx.gap(),
        ..Default::default()
    };
    if ctx.mode == RenderMode::Visual {
        out.leaves.push(LeafHit {
            block: block.clone(),
            rect,
            galley: None,
        });
    }
    out
}

fn render_math_block(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    content: &Range<usize>,
    width: f32,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let style = math_style(ctx.theme, ctx.typo);
    let src = text[content.clone()].trim();
    let inner_w = (width - 30.0).max(80.0);
    let math_h = liltmd_render::math::math_size_for(ui.ctx(), &style, src, true).y;
    let card_h = math_h + 14.0 * 2.0;
    let (rect, _response) = ui.allocate_exact_size(Vec2::new(width, card_h), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, ctx.theme.radius(6), p.math_bg);
    painter.rect_stroke(
        rect.shrink(0.5),
        ctx.theme.radius(6),
        Stroke::new(1.0, p.code_border),
        StrokeKind::Inside,
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                Pos2::new(rect.left() + 15.0, rect.top() + 14.0),
                Vec2::new(inner_w, (card_h - 28.0).max(1.0)),
            ))
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    let _ = show_math_in(&mut child, src, inner_w, true, &style);
    let _ = child;
    let mut out = BlockOutput {
        rect,
        height: rect.height(),
        ..Default::default()
    };
    if ctx.mode == RenderMode::Visual {
        out.leaves.push(LeafHit {
            block: block.clone(),
            rect,
            galley: None,
        });
    }
    out
}

fn render_quote(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    _block: &Block,
    children: &[Block],
    width: f32,
    editor: &mut Option<&mut dyn LeafEditor>,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let was_quote = ctx.quote;
    ctx.quote = true;
    let indent = 18.0;
    let start = ui.cursor().min;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 0.0), Sense::hover());
    let _ = rect;
    let mut out = BlockOutput::default();
    ui.allocate_ui_with_layout(
        Vec2::new(width, 0.0),
        egui::Layout::top_down(Align::Min),
        |ui| {
            ui.add_space(2.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                ui.vertical(|ui| {
                    ui.set_width((width - indent).max(80.0));
                    for (i, child) in children.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(ctx.gap() * 0.7);
                        }
                        let saved_w = ctx.column_width;
                        ctx.column_width = (width - indent).max(80.0);
                        let child_out = render_block_inner(ui, ctx, text, child, editor, marks);
                        ctx.column_width = saved_w;
                        out.merge(child_out);
                    }
                });
            });
            ui.add_space(2.0);
        },
    );
    ctx.quote = was_quote;
    let end = ui.cursor().min;
    let full = Rect::from_min_max(
        Pos2::new(start.x, start.y),
        Pos2::new(start.x + width, end.y),
    );
    // Left bar with a subtle rounded look.
    let bar = Rect::from_min_size(
        Pos2::new(full.left() + 3.0, full.top() + 2.0),
        Vec2::new(3.0, (full.height() - 4.0).max(0.0)),
    );
    ui.painter().rect_filled(bar, 2.0, p.quote_bar);
    out.rect = full;
    out.height = full.height();
    out
}

fn render_list(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    _block: &Block,
    list: &liltmd_core::markdown::ListBlock,
    width: f32,
    editor: &mut Option<&mut dyn LeafEditor>,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let start = ui.cursor().min;
    let mut out = BlockOutput::default();
    let marker_w = 24.0;
    for (idx, item) in list.items.iter().enumerate() {
        if idx > 0 {
            ui.add_space(if list.tight {
                ctx.gap() * 0.35
            } else {
                ctx.gap() * 0.8
            });
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // Marker column.
            let line_h = ctx.typo.doc_font_size * 1.45;
            let sense = if item.task.is_some() && ctx.mode == RenderMode::Visual {
                Sense::click()
            } else {
                Sense::hover()
            };
            let (mrect, mresp) = ui.allocate_exact_size(Vec2::new(marker_w, line_h), sense);
            let mut clicked_toggle = false;
            if let (Some(checked), RenderMode::Preview) = (item.task, ctx.mode) {
                use egui_phosphor::regular::{CHECK_CIRCLE, CIRCLE};
                ui.painter().text(
                    Pos2::new(mrect.left() + 9.0, mrect.center().y),
                    Align2::CENTER_CENTER,
                    if checked { CHECK_CIRCLE } else { CIRCLE },
                    widgets::phosphor(16.0),
                    if checked {
                        p.text_secondary
                    } else {
                        p.text_tertiary
                    },
                );
            } else if let Some(checked) = item.task {
                let cb = Rect::from_center_size(
                    Pos2::new(mrect.left() + 9.0, mrect.center().y),
                    Vec2::splat(15.0),
                );
                let bg = if checked {
                    p.accent
                } else if mresp.hovered() {
                    p.bg_hover
                } else {
                    p.bg_editor
                };
                let stroke = if checked { p.accent } else { p.border_strong };
                ui.painter().rect_filled(cb, ctx.theme.radius(4), bg);
                ui.painter().rect_stroke(
                    cb.shrink(0.5),
                    ctx.theme.radius(4),
                    Stroke::new(1.2, stroke),
                    StrokeKind::Inside,
                );
                if checked {
                    ui.painter().text(
                        cb.center(),
                        Align2::CENTER_CENTER,
                        egui_phosphor::regular::CHECK,
                        widgets::phosphor(11.0),
                        p.text_on_accent,
                    );
                }
                clicked_toggle = mresp.on_hover_cursor(CursorIcon::PointingHand).clicked();
            } else if list.ordered {
                let number = format!("{}.", list.start as usize + idx);
                ui.painter().text(
                    Pos2::new(mrect.left() + 16.0, mrect.center().y),
                    Align2::RIGHT_CENTER,
                    number,
                    FontId::new(ctx.typo.doc_font_size * 0.92, fonts::ui_medium()),
                    p.text_secondary,
                );
            } else {
                // Bullet: small dot, hollow for nested levels.
                let dot = Pos2::new(mrect.left() + 10.0, mrect.center().y);
                ui.painter().circle_filled(
                    dot,
                    2.6,
                    if ctx.quote {
                        p.text_secondary
                    } else {
                        p.accent
                    },
                );
            }
            if clicked_toggle {
                if let Some(cb_range) = &item.checkbox {
                    out.task_toggles.push(cb_range.clone());
                }
            }
            ui.vertical(|ui| {
                ui.set_width((width - marker_w).max(80.0));
                for (ci, child) in item.children.iter().enumerate() {
                    if ci > 0 {
                        ui.add_space(if list.tight {
                            ctx.gap() * 0.4
                        } else {
                            ctx.gap() * 0.7
                        });
                    }
                    let saved_w = ctx.column_width;
                    ctx.column_width = (width - marker_w).max(80.0);
                    let child_out = render_block_inner(ui, ctx, text, child, editor, marks);
                    ctx.column_width = saved_w;
                    out.merge(child_out);
                }
            });
        });
    }
    let end = ui.cursor().min;
    let full = Rect::from_min_max(
        Pos2::new(start.x, start.y),
        Pos2::new(start.x + width, end.y),
    );
    out.rect = full;
    out.height = full.height();
    out
}

fn render_table(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    table: &TableBlock,
    width: f32,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let pad_x = table::PAD_X;
    let (header_base, body_base) = table::table_bases(ctx.theme, ctx.typo);
    let geometry = table::table_geometry(
        ui,
        text,
        table,
        width,
        ctx.theme,
        ctx.typo,
        table::TableFlavor::Preview,
    );
    let col_w = &geometry.col_w;

    let start = ui.cursor().min;
    let (alloc_rect, _) = ui.allocate_exact_size(Vec2::new(width, 0.0), Sense::hover());
    let _ = alloc_rect;
    let mut out = BlockOutput::default();
    let row_x = start.x;
    let table_rect = Rect::from_min_max(
        Pos2::new(row_x, start.y),
        Pos2::new(row_x + width, start.y + geometry.total_height),
    );
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    let visible = geometry.visible_row_range(start.y, ui.clip_rect());

    for row_idx in visible {
        let y = start.y + geometry.row_top(row_idx);
        let row_h = geometry.row_height(row_idx);
        let (row, base) = if row_idx == 0 {
            (&table.header, &header_base)
        } else {
            let Some(row) = table.rows.get(row_idx - 1) else {
                break;
            };
            (row, &body_base)
        };
        if row_idx == 0 {
            let header_rect = Rect::from_min_size(Pos2::new(row_x, y), Vec2::new(width, row_h));
            painter.rect_filled(
                Rect::from_min_max(
                    header_rect.min,
                    Pos2::new(header_rect.right(), header_rect.top() + 7.0),
                ),
                egui::CornerRadius {
                    nw: 6,
                    ne: 6,
                    sw: 0,
                    se: 0,
                },
                p.table_header,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(header_rect.left(), header_rect.top() + 7.0),
                    header_rect.max,
                ),
                egui::CornerRadius::ZERO,
                p.table_header,
            );
        }
        let mut x = row_x;
        for (c, &col_width) in col_w.iter().enumerate() {
            let preview = ctx.mode == RenderMode::Preview;
            let (galley, cell_links) = match row.cells.get(c) {
                Some(cell) if preview => table::layout_cell_galley_with_marks_and_links(
                    ui,
                    text,
                    &cell.content,
                    ctx.theme,
                    ctx.typo,
                    base,
                    f32::INFINITY,
                    true,
                    marks,
                ),
                Some(cell) => (
                    table::layout_cell_galley_with_marks(
                        ui,
                        text,
                        &cell.content,
                        ctx.theme,
                        ctx.typo,
                        base,
                        f32::INFINITY,
                        true,
                        marks,
                    ),
                    Vec::new(),
                ),
                None => (
                    table::layout_empty_cell_galley(ui, base, ctx.theme),
                    Vec::new(),
                ),
            };
            let align = table.alignments.get(c).copied().unwrap_or(Alignment::None);
            let cell_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(col_width, row_h));
            let saved_clip = ui.clip_rect();
            ui.shrink_clip_rect(cell_rect);
            let cell_painter = ui.painter().with_clip_rect(ui.clip_rect());
            if let Some(dest) = paint_table_cell(
                ui,
                ctx,
                &cell_painter,
                cell_rect,
                galley,
                align,
                pad_x,
                text,
                &row.cells.get(c).map_or(0..0, |cell| cell.content.clone()),
                &cell_links,
            ) {
                out.open_links.push(dest);
            }
            ui.set_clip_rect(saved_clip);
            x += col_width;
        }
        painter.line_segment(
            [
                Pos2::new(row_x, y + row_h - 0.5),
                Pos2::new(row_x + width, y + row_h - 0.5),
            ],
            Stroke::new(1.0, p.table_border),
        );
    }
    // Outer border on top of everything.
    ui.painter().rect_stroke(
        table_rect,
        ctx.theme.radius(6),
        Stroke::new(1.0, p.table_border),
        StrokeKind::Inside,
    );
    // Reserve the space for the table in the parent layout.
    let used = Vec2::new(width, table_rect.height());
    ui.allocate_exact_size(used, Sense::hover());
    out.rect = table_rect;
    out.height = table_rect.height();
    out
}

#[allow(clippy::too_many_arguments)]
fn paint_table_cell(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    painter: &egui::Painter,
    rect: Rect,
    galley: Arc<egui::Galley>,
    align: Alignment,
    pad_x: f32,
    text: &str,
    content: &Range<usize>,
    links: &[links::InlineLink],
) -> Option<String> {
    let g = galley.size();
    let x = match align {
        Alignment::Center => rect.center().x - g.x / 2.0,
        Alignment::Right => rect.right() - pad_x - g.x,
        _ => rect.left() + pad_x,
    };
    let y = rect.center().y - g.y / 2.0;
    paint_card_text(
        ui,
        ctx,
        painter,
        Pos2::new(x, y),
        galley,
        ctx.theme.palette.text_primary,
        text,
        content,
        CardText::Inline,
        links,
    )
}

fn render_footnote_def(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    label: &str,
    children: &[Block],
    width: f32,
    editor: &mut Option<&mut dyn LeafEditor>,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let start = ui.cursor().min;
    let mut out = BlockOutput::default();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mrect, _) = ui.allocate_exact_size(
            Vec2::new(28.0, ctx.typo.doc_font_size * 1.5),
            Sense::hover(),
        );
        ui.painter().text(
            Pos2::new(mrect.left() + 16.0, mrect.center().y),
            Align2::RIGHT_CENTER,
            format!("[{label}]"),
            FontId::new(ctx.typo.doc_font_size * 0.75, fonts::ui_semibold()),
            p.accent_text,
        );
        ui.vertical(|ui| {
            ui.set_width((width - 28.0).max(80.0));
            let saved = ctx.column_width;
            ctx.column_width = (width - 28.0).max(80.0);
            for (i, child) in children.iter().enumerate() {
                if i > 0 {
                    ui.add_space(ctx.gap() * 0.5);
                }
                let co = render_block_inner(ui, ctx, text, child, editor, marks);
                out.merge(co);
            }
            ctx.column_width = saved;
        });
    });
    let end = ui.cursor().min;
    out.rect = Rect::from_min_max(
        Pos2::new(start.x, start.y),
        Pos2::new(start.x + width, end.y),
    );
    out.height = out.rect.height();
    let _ = block;
    out
}

#[allow(clippy::too_many_arguments)]
fn marked_label_galley(
    ui: &Ui,
    text: &str,
    range: Range<usize>,
    fallback: &str,
    font: FontId,
    color: Color32,
    wrap_width: f32,
    theme: &Theme,
    marks: Option<&SearchHighlights<'_>>,
) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let mut append = |s: &str, mark: Option<bool>| {
        if s.is_empty() {
            return;
        }
        let mut fmt = TextFormat {
            font_id: font.clone(),
            color,
            ..Default::default()
        };
        apply_mark_format(&mut fmt, theme, mark);
        job.append(s, 0.0, fmt);
    };
    let exact = text.get(range.clone()) == Some(fallback);
    if exact {
        for (piece, mark) in marked_pieces(text, range, marks) {
            append(&text[piece], mark);
        }
    } else {
        append(fallback, None);
    }
    ui.fonts_mut(|f| f.layout_job(job))
}

#[allow(clippy::too_many_arguments)]
fn render_frontmatter(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    fm: &liltmd_core::markdown::FrontMatter,
    width: f32,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let start = ui.cursor().min;
    let pad = 12.0;
    let row_h = 24.0;
    let title_h = 22.0;
    let entries = &fm.entries;
    let rows = entries.len().max(1);
    let card_h = title_h + rows as f32 * row_h + pad * 2.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, card_h), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, ctx.theme.radius(6), p.bg_subtle);
    painter.rect_stroke(
        rect.shrink(0.5),
        ctx.theme.radius(6),
        Stroke::new(1.0, p.border_subtle),
        StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(rect.left() + pad, rect.top() + pad + 6.0),
        Align2::LEFT_CENTER,
        format!("FRONT MATTER · {}", fm.format.to_uppercase()),
        FontId::new(10.0, fonts::ui_semibold()),
        p.text_tertiary,
    );
    let mut y = rect.top() + pad + title_h;
    if entries.is_empty() {
        painter.text(
            Pos2::new(rect.left() + pad, y + row_h / 2.0),
            Align2::LEFT_CENTER,
            "(empty)",
            FontId::new(12.0, fonts::family(fonts::MONO_ITALIC)),
            p.text_tertiary,
        );
    }
    for entry in entries {
        let key_font = FontId::new(12.0, fonts::family(fonts::MONO_SEMIBOLD));
        let key_galley = marked_label_galley(
            ui,
            text,
            entry.key_range.clone(),
            &entry.key,
            key_font,
            p.accent_text,
            f32::INFINITY,
            ctx.theme,
            marks,
        );
        let key_w = key_galley.size().x;
        let _ = paint_card_text(
            ui,
            ctx,
            &painter,
            Pos2::new(
                rect.left() + pad,
                y + (row_h - key_galley.size().y).max(0.0) / 2.0,
            ),
            key_galley,
            p.accent_text,
            text,
            &entry.key_range,
            CardText::Verbatim,
            &[],
        );
        let max_val_w = (width - pad * 3.0 - key_w).max(60.0);
        let val_galley = marked_label_galley(
            ui,
            text,
            entry.value_range.clone(),
            &entry.value,
            FontId::new(ctx.typo.doc_font_size * 0.82, fonts::ui()),
            p.text_secondary,
            max_val_w,
            ctx.theme,
            marks,
        );
        let _ = paint_card_text(
            ui,
            ctx,
            &painter,
            Pos2::new(
                rect.left() + pad * 2.0 + key_w,
                y + (row_h - val_galley.size().y).max(0.0) / 2.0,
            ),
            val_galley,
            p.text_secondary,
            text,
            &entry.value_range,
            CardText::Verbatim,
            &[],
        );
        y += row_h;
    }
    let _ = start;
    let _ = block;
    BlockOutput {
        rect,
        height: rect.height(),
        ..Default::default()
    }
}

fn render_raw_card(
    ui: &mut Ui,
    ctx: &mut RenderCtx,
    text: &str,
    block: &Block,
    content: &Range<usize>,
    width: f32,
    label: &str,
    marks: Option<&SearchHighlights<'_>>,
) -> BlockOutput {
    let p = ctx.theme.palette;
    let mono_size = (ctx.typo.doc_font_size * 0.84).clamp(11.0, 15.0);
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = (width - 28.0).max(80.0);
    let font = FontId::new(mono_size, fonts::mono());
    for (piece, mark) in marked_pieces(text, content.clone(), marks) {
        let mut fmt = TextFormat {
            font_id: font.clone(),
            color: p.text_secondary,
            ..Default::default()
        };
        apply_mark_format(&mut fmt, ctx.theme, mark);
        job.append(&text[piece], 0.0, fmt);
    }
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let card_h = galley.size().y + 46.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, card_h), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect_filled(rect, ctx.theme.radius(6), p.code_bg);
    painter.rect_stroke(
        rect.shrink(0.5),
        ctx.theme.radius(6),
        Stroke::new(1.0, p.code_border),
        StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(rect.left() + 14.0, rect.top() + 16.0),
        Align2::LEFT_CENTER,
        label,
        FontId::new(10.5, fonts::ui_semibold()),
        p.text_tertiary,
    );
    let _ = paint_card_text(
        ui,
        ctx,
        &painter,
        Pos2::new(rect.left() + 14.0, rect.top() + 34.0),
        galley,
        p.text_secondary,
        text,
        content,
        CardText::Verbatim,
        &[],
    );
    let mut out = BlockOutput {
        rect,
        height: rect.height(),
        ..Default::default()
    };
    if ctx.mode == RenderMode::Visual {
        out.leaves.push(LeafHit {
            block: block.clone(),
            rect,
            galley: None,
        });
    }
    out
}

/// Estimate the rendered height of a block before it has been measured. Used
/// by the preview's virtualization for off-screen blocks.
pub fn estimate_block_height(
    text: &str,
    block: &Block,
    typo: &TypographySettings,
    column_width: f32,
) -> f32 {
    let line_h = typo.doc_font_size * 1.5;
    let chars_per_line = (column_width / (typo.doc_font_size * 0.5)).max(12.0);
    let approx_lines = |range: &Range<usize>| -> f32 {
        let s = text.get(range.clone()).unwrap_or("");
        let mut lines = 0.0f32;
        for line in s.split('\n') {
            let chars = line.chars().count() as f32;
            lines += (chars / chars_per_line).ceil().max(1.0);
        }
        lines.max(1.0)
    };
    match &block.kind {
        BlockKind::Paragraph { content } => approx_lines(content) * line_h + 2.0,
        BlockKind::Heading { level, content, .. } => {
            let size = typo.heading_size(*level);
            ((content.end.saturating_sub(content.start) as f32
                / (column_width / (size * 0.52)).max(8.0))
            .ceil()
            .max(1.0))
                * size
                * 1.22
        }
        BlockKind::CodeBlock(cb) => {
            let lines = text
                .get(cb.content.clone())
                .unwrap_or("")
                .matches('\n')
                .count()
                .max(1) as f32;
            lines * (typo.doc_font_size * 0.86 * 1.58) + 62.0
        }
        BlockKind::MathBlock { .. } => 96.0,
        BlockKind::BlockQuote { children } => {
            children
                .iter()
                .map(|c| estimate_block_height(text, c, typo, column_width - 18.0) + 8.0)
                .sum::<f32>()
                + 6.0
        }
        BlockKind::List(list) => list
            .items
            .iter()
            .map(|item| {
                item.children
                    .iter()
                    .map(|c| estimate_block_height(text, c, typo, column_width - 24.0))
                    .sum::<f32>()
                    + 8.0
            })
            .sum::<f32>(),
        BlockKind::Table(table) => (table.rows.len() as f32 + 1.0) * (line_h * 0.92 + 14.0) + 4.0,
        BlockKind::ThematicBreak => 22.0,
        BlockKind::HtmlBlock { .. } | BlockKind::Unknown { .. } => 90.0,
        BlockKind::FootnoteDef { children, .. } => {
            children
                .iter()
                .map(|c| estimate_block_height(text, c, typo, column_width - 28.0))
                .sum::<f32>()
                + 8.0
        }
        BlockKind::FrontMatter(fm) => 56.0 + fm.entries.len() as f32 * 24.0,
    }
}

/// Estimate the vertical gap used between top-level blocks.
pub fn block_gap(typo: &TypographySettings, block: &Block, next: Option<&Block>) -> f32 {
    let density = typo.density_scale();
    let base = 10.0 * density;
    let heading_extra = |b: &Block| match &b.kind {
        BlockKind::Heading { level, .. } => match level {
            1 => 20.0,
            2 => 16.0,
            _ => 10.0,
        },
        BlockKind::FrontMatter(_) => 12.0,
        BlockKind::CodeBlock(_) | BlockKind::MathBlock { .. } | BlockKind::Table(_) => 4.0,
        _ => 0.0,
    };
    base + heading_extra(block) * 0.6 + next.map(heading_extra).unwrap_or(0.0) * 0.6
}

/// Check whether a parsed document has any frontmatter heading-level etc.
pub fn doc_has_blocks(parsed: &ParsedDoc) -> bool {
    !parsed.blocks.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ResolvedTheme, Theme, TypographySettings};

    fn marked_text(job: &egui::text::LayoutJob, background: Color32) -> String {
        let mut out = String::new();
        for section in &job.sections {
            if section.format.background == background {
                let range = section.byte_range.start.0..section.byte_range.end.0;
                out.push_str(&job.text[range]);
            }
        }
        out
    }

    fn inline_job_for(
        text: &str,
        hide_markers: bool,
        marks: Option<&SearchHighlights<'_>>,
    ) -> (egui::text::LayoutJob, Theme) {
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let base = InlineBase::body(&theme, &typo, false);
        let job = inline_job_with_marks(
            text,
            &(0..text.len()),
            &theme,
            &typo,
            &base,
            600.0,
            hide_markers,
            marks,
        );
        (job, theme)
    }

    #[test]
    fn geist_document_styles_keep_code_monospace() {
        let theme = Theme::new(ResolvedTheme::Light);
        let typo: TypographySettings = serde_json::from_str(r#"{"doc_font":"geist"}"#).unwrap();
        let ctx = egui::Context::default();
        fonts::install_with_ui_font(&ctx, fonts::UiFont::SourceSans3);
        let body = InlineBase::body(&theme, &typo, false);
        let heading = InlineBase::heading(&theme, &typo, 1);
        let (header, cell) = table::table_bases(&theme, &typo);
        for (base, text, face) in [
            (&body, "plain", "geist-regular"),
            (&body, "*italic*", "geist-italic"),
            (&body, "**bold**", "geist-bold"),
            (&body, "`code`", "plexmono-medium"),
            (&heading, "Title", "geist-bold"),
            (&header, "Column", "geist-bold"),
            (&cell, "Cell", "geist-regular"),
        ] {
            let job = inline_job(text, &(0..text.len()), &theme, &typo, base, 600., true);
            let family = &job.sections[0].format.font_id.family;
            ctx.fonts(|f| assert_eq!(f.definitions().families[family][0], face, "{text}"));
        }
    }

    #[test]
    fn inline_marks_map_through_formatting_and_unicode() {
        let text = "Intro **bold** and *café*.";
        let bold = text.find("bold").unwrap();
        let cafe = text.find("café").unwrap();
        let matches = vec![bold..bold + 4, cafe..cafe + "café".len()];
        let marks = SearchHighlights::new(&matches, 1, Some(7), 1);
        let (job, theme) = inline_job_for(text, true, Some(&marks));
        let p = theme.palette;
        assert_eq!(job.text, "Intro bold and café.");
        assert_eq!(marked_text(&job, p.mark_bg), "bold");
        assert_eq!(marked_text(&job, p.accent), "café");
        for section in &job.sections {
            if section.format.background == p.accent {
                assert_eq!(section.format.color, p.text_on_accent);
            }
            if section.format.background == p.mark_bg {
                assert_ne!(section.format.color, p.text_on_accent);
            }
        }
    }

    #[test]
    fn inline_marks_span_hidden_markers_but_ignore_hidden_only_matches() {
        let text = "**bold**";
        let whole_range = 0..8;
        let whole = SearchHighlights::new(std::slice::from_ref(&whole_range), 0, Some(7), 1);
        let (job, theme) = inline_job_for(text, true, Some(&whole));
        assert_eq!(job.text, "bold");
        assert_eq!(marked_text(&job, theme.palette.accent), "bold");

        let marker_range = 0..2;
        let markers = SearchHighlights::new(std::slice::from_ref(&marker_range), 0, Some(7), 1);
        let (job, theme) = inline_job_for(text, true, Some(&markers));
        assert_eq!(job.text, "bold");
        assert!(marked_text(&job, theme.palette.mark_bg).is_empty());
        assert!(marked_text(&job, theme.palette.accent).is_empty());

        let normal = SearchHighlights::new(std::slice::from_ref(&whole_range), 1, Some(7), 1);
        let (job, theme) = inline_job_for(text, true, Some(&normal));
        assert_eq!(marked_text(&job, theme.palette.mark_bg), "bold");
        assert!(marked_text(&job, theme.palette.accent).is_empty());

        let mixed = "one **two** three";
        let all_range = 0..mixed.len();
        let all = SearchHighlights::new(std::slice::from_ref(&all_range), 0, Some(7), 1);
        let (job, theme) = inline_job_for(mixed, true, Some(&all));
        assert_eq!(job.text, "one two three");
        assert_eq!(marked_text(&job, theme.palette.accent), "one two three");
    }

    #[test]
    fn inline_marks_handle_links_math_and_invalid_ranges() {
        let text = "See [docs](https://example.com) and $x^2$.";
        let docs = text.find("docs").unwrap();
        let url = text.find("example").unwrap();
        let math = text.find("x^2").unwrap();

        let link_range = docs..docs + 4;
        let link = SearchHighlights::new(std::slice::from_ref(&link_range), 1, Some(7), 1);
        let (job, theme) = inline_job_for(text, true, Some(&link));
        assert_eq!(marked_text(&job, theme.palette.mark_bg), "docs");

        let url_range = url..url + 7;
        let url_only = SearchHighlights::new(std::slice::from_ref(&url_range), 1, Some(7), 1);
        let (job, theme) = inline_job_for(text, true, Some(&url_only));
        assert!(marked_text(&job, theme.palette.mark_bg).is_empty());

        let math_range = math..math + 3;
        let math_marks = SearchHighlights::new(std::slice::from_ref(&math_range), 1, Some(7), 1);
        let (job, theme) = inline_job_for(text, true, Some(&math_marks));
        assert!(job.text.contains("x²"));
        assert_eq!(marked_text(&job, theme.palette.mark_bg), "x²");

        let unicode = "héllo café";
        let cafe = unicode.find("café").unwrap();
        let unicode_range = cafe..cafe + "café".len();
        let unicode_marks =
            SearchHighlights::new(std::slice::from_ref(&unicode_range), 1, Some(7), 1);
        let (job, theme) = inline_job_for(unicode, true, Some(&unicode_marks));
        assert_eq!(marked_text(&job, theme.palette.mark_bg), "café");

        // Stale out-of-bounds and mid-codepoint ranges are ignored.
        let stale_ranges = [0..999, 1..2, cafe + 3..cafe + 4];
        let stale = SearchHighlights::new(&stale_ranges, 1, Some(7), 1);
        let (job, theme) = inline_job_for(unicode, true, Some(&stale));
        assert!(marked_text(&job, theme.palette.mark_bg).is_empty());
        assert!(marked_text(&job, theme.palette.accent).is_empty());
    }

    #[test]
    fn tall_card_defers_offscreen_tokens_but_keeps_all_text() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let body = "let value = 42;\r\n\r\n".repeat(300);
        let text = format!("```rust\r\n{body}fn last() {{}}\r\n```\r\n");
        let parsed = liltmd_core::parse_markdown(&text);
        let mut cache = CodeCache::new();
        let mut paint = |depth: f32| {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(450.0);
                ui.set_clip_rect(Rect::from_min_size(
                    ui.cursor().min,
                    Vec2::new(450.0, depth),
                ));
                let mut rt = RenderCtx {
                    selection: &mut Default::default(),
                    theme: &theme,
                    typo: &typo,
                    mode: RenderMode::Preview,
                    column_width: 450.0,
                    code_cache: &mut cache,
                    quote: false,
                    show_markers: false,
                };
                render_block(ui, &mut rt, &text, &parsed.blocks[0]);
            });
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .find_map(|s| match s.shape {
                    egui::Shape::Text(t) if t.galley.text().contains("fn last") => Some(t.galley),
                    _ => None,
                })
                .expect("selection covers the entire card")
        };
        let first = paint(240.0);
        let full = paint(20000.0);
        assert_eq!(first.text(), full.text());
        assert_eq!(first.size(), full.size());
        assert_eq!(first.job.sections[0], full.job.sections[0]);
        assert!(first.job.sections.len() < full.job.sections.len() / 2);
    }

    #[test]
    fn code_card_reuses_layout_without_stale_text_or_styles() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let mut cache = CodeCache::new();
        let light = Theme::new(ResolvedTheme::Light);
        let dark = Theme::new(ResolvedTheme::Dark);
        let typo = TypographySettings::default();
        let mut paint = |name: &str, theme: &Theme, width: f32, search: bool| {
            let text = format!("```rust\nfn {name}() {{ let value = 42; }}\n```\n");
            let parsed = liltmd_core::parse_markdown(&text);
            let start = text.find(name).unwrap();
            let range = start..start + name.len();
            let marks = SearchHighlights::new(std::slice::from_ref(&range), 0, Some(1), 0);
            let mut out = ctx.run_ui(Default::default(), |ui| {
                ui.set_width(width);
                let mut rt = RenderCtx {
                    selection: &mut Default::default(),
                    theme,
                    typo: &typo,
                    mode: RenderMode::Preview,
                    column_width: width,
                    code_cache: &mut cache,
                    quote: false,
                    show_markers: false,
                };
                render_block_with_marks(
                    ui,
                    &mut rt,
                    &text,
                    &parsed.blocks[0],
                    search.then_some(&marks),
                );
            });
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .find_map(|s| match s.shape {
                    egui::Shape::Text(t) if t.galley.text().starts_with("fn ") => Some(t.galley),
                    _ => None,
                })
                .expect("painted code")
        };
        assert!(paint("old", &light, 500.0, false).text().contains("old"));
        let edited = paint("new", &light, 500.0, false);
        assert!(edited.text().contains("new"), "{}", edited.text());
        CODE_JOBS.set(0);
        let warm = paint("new", &light, 500.0, false);
        assert_eq!(warm.text(), edited.text());
        assert_eq!(CODE_JOBS.get(), 0);
        let themed = paint("new", &dark, 500.0, false);
        assert_ne!(
            themed.job.sections[0].format.color,
            warm.job.sections[0].format.color
        );
        let narrow = paint("new", &dark, 120.0, false);
        assert!(narrow.rows.len() > themed.rows.len());
        let marked = paint("new", &dark, 120.0, true);
        assert_eq!(marked_text(&marked.job, dark.palette.accent), "new");
        let clear = paint("new", &dark, 120.0, false);
        assert!(marked_text(&clear.job, dark.palette.accent).is_empty());
    }

    #[test]
    fn code_job_marks_map_across_crlf_and_unicode() {
        let text = "```rust\r\nfn main() {\r\n    let café = 1;\r\n}\r\n```\r\n";
        let parsed = liltmd_core::parse_markdown(text);
        let cb = parsed
            .blocks
            .iter()
            .find_map(|b| match &b.kind {
                BlockKind::CodeBlock(cb) => Some(cb),
                _ => None,
            })
            .expect("code block");
        let cafe = text.find("café").unwrap();
        let lines = liltmd_core::highlight::highlight_code(&text[cb.content.clone()], &cb.info);
        let theme = Theme::new(ResolvedTheme::Dark);
        let typo = TypographySettings::default();
        let cafe_range = cafe..cafe + "café".len();
        let marks = SearchHighlights::new(std::slice::from_ref(&cafe_range), 0, Some(7), 1);
        let job = build_code_job(text, cb, &lines, &theme, &typo, 400.0, Some(&marks));
        assert!(job.text.contains("café"));
        assert_eq!(marked_text(&job, theme.palette.accent), "café");

        let stale_range = cafe..9999;
        let stale = SearchHighlights::new(std::slice::from_ref(&stale_range), 0, Some(7), 1);
        let job = build_code_job(text, cb, &lines, &theme, &typo, 400.0, Some(&stale));
        assert!(marked_text(&job, theme.palette.accent).is_empty());
    }

    #[test]
    fn source_job_text_is_byte_exact_in_both_themes() {
        let text =
            "---\ntitle: café\n---\n# **Bold** café\n\n- item `code`\n\n```rust\nfn x() {}\n```\n";
        let parsed = liltmd_core::parse_markdown(text);
        let typo = TypographySettings::default();
        for theme in [
            Theme::new(ResolvedTheme::Light),
            Theme::new(ResolvedTheme::Dark),
        ] {
            let mut code = CodeCache::new();
            let mut cache = crate::views::source::StyleCache::new();
            let job = crate::views::source::build_markdown_job_range(
                text,
                Some(&parsed),
                &theme,
                &typo,
                &mut code,
                &mut cache,
                700.0,
                0..text.len(),
            );
            assert_eq!(job.text, text);
        }
    }

    #[test]
    fn source_highlights_paint_visible_rows_and_active_colors() {
        let theme = Theme::new(ResolvedTheme::Light);
        let p = theme.palette;
        let text = "héllo world\nsecond line";
        let make_job = || {
            egui::text::LayoutJob::simple(
                text.to_string(),
                FontId::new(14.0, FontFamily::Monospace),
                Color32::BLACK,
                500.0,
            )
        };
        egui::__run_test_ui(|ui| {
            let base = ui.fonts_mut(|f| f.layout_job(make_job()));
            let base_indices: usize = base.rows.iter().map(|r| r.visuals.mesh.indices.len()).sum();
            let world = 7..12;
            let marks = SearchHighlights::new(std::slice::from_ref(&world), 0, Some(1), 1);
            let out = source_galley_with_highlights(&base, text, &marks, 0..text.len(), &theme)
                .expect("active highlight");
            assert!(out.rows[0]
                .visuals
                .mesh
                .vertices
                .iter()
                .any(|v| v.color == p.accent));
            assert!(out.rows[0]
                .visuals
                .mesh
                .vertices
                .iter()
                .any(|v| v.color == p.text_on_accent));
            let base_after: usize = base.rows.iter().map(|r| r.visuals.mesh.indices.len()).sum();
            assert_eq!(base_after, base_indices, "base galley must not be mutated");

            // Matches outside the visible byte window are not painted.
            assert!(source_galley_with_highlights(&base, text, &marks, 0..4, &theme).is_none());
            // Stale out-of-bounds and mid-codepoint ranges are ignored.
            let stale_ranges = [7..999, 1..2];
            let stale = SearchHighlights::new(&stale_ranges, 0, Some(1), 1);
            assert!(
                source_galley_with_highlights(&base, text, &stale, 0..text.len(), &theme).is_none()
            );
            // An ordinary (non-active) mark uses the mark token.
            let normal = SearchHighlights::new(std::slice::from_ref(&world), 1, Some(1), 1);
            let out2 = source_galley_with_highlights(&base, text, &normal, 0..text.len(), &theme)
                .expect("normal highlight");
            assert!(out2.rows[0]
                .visuals
                .mesh
                .vertices
                .iter()
                .any(|v| v.color == p.mark_bg));
        });
    }

    #[test]
    fn large_preview_table_clips_unsampled_wide_cell_to_its_column() {
        let ctx = egui::Context::default();
        fonts::install(&ctx);
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let width = 300.0f32;
        let narrow = "i".repeat(48);
        let wide = "W".repeat(40);
        let mut text = String::from("| i | i |\n| --- | --- |\n");
        for i in 0..300 {
            if i == 100 {
                text.push_str(&format!("| {wide} | i |\n"));
            } else {
                text.push_str(&format!("| {narrow} | {narrow} |\n"));
            }
        }
        let parsed = liltmd_core::parse_markdown(&text);
        let (block, table) = parsed
            .blocks
            .iter()
            .find_map(|block| match &block.kind {
                BlockKind::Table(table) => Some((block.clone(), table.clone())),
                _ => None,
            })
            .expect("table block");
        let mut geometry: Option<Arc<table::TableGeometry>> = None;
        let mut warm = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(width);
            geometry = Some(table::table_geometry(
                ui,
                &text,
                &table,
                width,
                &theme,
                &typo,
                table::TableFlavor::Preview,
            ));
        });
        warm.textures_delta.clear();
        let geometry = geometry.expect("geometry");
        let target = 101usize;
        let mut code_cache = CodeCache::new();
        let mut origin = Pos2::ZERO;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_width(width);
            origin = ui.cursor().min;
            ui.set_clip_rect(Rect::from_min_size(
                Pos2::new(origin.x, origin.y + geometry.row_top(target)),
                Vec2::new(width, geometry.row_height(target)),
            ));
            let mut render_ctx = RenderCtx {
                selection: &mut Default::default(),
                theme: &theme,
                typo: &typo,
                mode: RenderMode::Preview,
                column_width: width,
                code_cache: &mut code_cache,
                quote: false,
                show_markers: false,
            };
            render_block_with_marks(ui, &mut render_ctx, &text, &block, None);
        });
        output.textures_delta.clear();
        let wide_shape = output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text_shape) if text_shape.galley.job.text.contains(&wide) => {
                    Some((clipped, text_shape))
                }
                _ => None,
            })
            .expect("wide unsampled cell painted");
        assert!(
            wide_shape.1.galley.size().x > geometry.col_w[0],
            "fixture must overflow its column"
        );
        let col_right = origin.x + geometry.col_w[0];
        assert!(
            wide_shape.0.clip_rect.right() <= col_right + 0.01,
            "wide cell clip {:?} crosses column right {col_right}",
            wide_shape.0.clip_rect
        );
        assert!(wide_shape.0.clip_rect.left() >= origin.x - 0.01);

        let second_col = output
            .shapes
            .iter()
            .find(|clipped| {
                matches!(&clipped.shape, egui::Shape::Text(text_shape)
                if text_shape.pos.x >= col_right && text_shape.galley.job.text == "i")
            })
            .expect("second column cell painted");
        assert!(second_col.clip_rect.left() >= col_right - 0.01);
        assert!(second_col.clip_rect.right() <= origin.x + width + 0.01);
    }
}
