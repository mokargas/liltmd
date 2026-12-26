//! Markdown source editor: syntax-highlighted monospace editing with line
//! numbers, configurable wrapping and synchronized scrolling.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, text::CCursor, text::LayoutJob, Align, Color32, FontFamily, FontId, Pos2, Rect, Stroke,
    TextFormat, Ui, Vec2,
};
use seemd_core::highlight::{highlight_code, TokenKind};
use seemd_core::markdown::{BlockKind, ParsedDoc};
use seemd_core::text::{line_of_offset, line_starts};
use seemd_core::Transaction;

use crate::doc::{OpenDoc, ParseService};
use crate::fonts;
use crate::sync::{SyncState, ViewKind};
use crate::theme::{Theme, TypographySettings};

#[derive(Debug, Clone)]
pub struct RunStyle {
    pub family: FontFamily,
    pub size: f32,
    pub color: Color32,
    pub background: Color32,
    pub underline: Stroke,
    pub strikethrough: Stroke,
}

impl RunStyle {
    fn new(family: FontFamily, size: f32, color: Color32) -> Self {
        Self {
            family,
            size,
            color,
            background: Color32::TRANSPARENT,
            underline: Stroke::NONE,
            strikethrough: Stroke::NONE,
        }
    }
}

/// A non-overlapping styled run covering part of the source text.
#[derive(Clone)]
pub struct Run {
    pub range: Range<usize>,
    pub style: RunStyle,
}

/// Cached styling for one top-level block, with ranges relative to the block
/// start. Reused across edits as long as the block's text (and the theme /
/// source font size) is unchanged, so typing in one paragraph does not re-parse
/// inline markup or rebuild runs for the other thousands of blocks.
#[derive(Clone)]
pub struct StyleCacheEntry {
    pub text_hash: u64,
    pub style_key: u64,
    pub block_len: usize,
    pub runs: Vec<Run>,
}

pub type StyleCache = std::collections::HashMap<usize, StyleCacheEntry>;

/// Apply `style` to `range`, splitting existing runs as needed.
fn set_range(runs: &mut Vec<Run>, range: Range<usize>, style: RunStyle) {
    let start = range.start;
    let end = range.end;
    if start >= end {
        return;
    }
    let mut out = Vec::with_capacity(runs.len() + 4);
    for run in runs.drain(..) {
        if run.range.end <= start || run.range.start >= end {
            out.push(run);
            continue;
        }
        if run.range.start < start {
            out.push(Run {
                range: run.range.start..start,
                style: run.style.clone(),
            });
        }
        let overlap_start = run.range.start.max(start);
        let overlap_end = run.range.end.min(end);
        out.push(Run {
            range: overlap_start..overlap_end,
            style: style.clone(),
        });
        if run.range.end > end {
            out.push(Run {
                range: end..run.range.end,
                style: run.style.clone(),
            });
        }
    }
    out.sort_by_key(|r| r.range.start);
    *runs = out;
}

fn syntax_color(theme: &Theme, kind: TokenKind) -> Color32 {
    theme.syntax.color(kind)
}

/// Build the highlighted layout job for the Markdown source.
pub fn build_markdown_job(
    text: &str,
    parsed: Option<&ParsedDoc>,
    theme: &Theme,
    typography: &TypographySettings,
    code_cache: &mut crate::rich::CodeCache,
    style_cache: &mut StyleCache,
    wrap_width: f32,
) -> LayoutJob {
    let p = &theme.palette;
    let size = typography.source_font_size;
    let mono = fonts::mono();
    let line_height = size * 1.62;
    let base = RunStyle::new(mono.clone(), size, p.text_primary);

    let marker_style = RunStyle::new(mono.clone(), size, p.text_tertiary);
    let mut strong = base.clone();
    strong.family = fonts::family(fonts::MONO_BOLD);
    let mut emphasis = base.clone();
    emphasis.family = fonts::family(fonts::MONO_ITALIC);
    let mut code_style = base.clone();
    code_style.family = fonts::family(fonts::MONO_MEDIUM);
    code_style.color = syntax_color(theme, TokenKind::String);
    // No background tint: the whole editor is monospace already, and per-glyph
    // background meshes made large documents measurably slower to lay out.
    let mut link_style = base.clone();
    link_style.color = p.accent_text;
    link_style.underline = Stroke::new(1.0, p.accent_text);
    let mut strike_style = base.clone();
    strike_style.color = p.text_secondary;
    strike_style.strikethrough = Stroke::new(1.0, p.text_secondary);
    let mut math_style = base.clone();
    math_style.color = syntax_color(theme, TokenKind::Function);
    let mut heading_style = base.clone();
    heading_style.family = fonts::family(fonts::MONO_SEMIBOLD);
    heading_style.color = p.text_primary;
    let mut list_marker = base.clone();
    list_marker.color = p.accent_text;
    let mut muted = base.clone();
    muted.color = p.text_tertiary;
    let mut quote_marker = base.clone();
    quote_marker.color = p.quote_bar;

    // Fingerprint of everything the block styles depend on, besides the block
    // text itself.
    let style_key = {
        let mut buf = Vec::with_capacity(96);
        buf.push(theme.is_dark() as u8);
        buf.extend_from_slice(&size.to_bits().to_le_bytes());
        for c in [
            p.bg_app,
            p.bg_editor,
            p.bg_panel,
            p.text_primary,
            p.text_secondary,
            p.text_tertiary,
            p.accent,
            p.accent_text,
            p.code_bg,
            p.quote_bar,
            p.border_subtle,
            p.text_disabled,
        ] {
            buf.extend_from_slice(&[c.r(), c.g(), c.b(), c.a()]);
        }
        for c in [
            theme.syntax.plain,
            theme.syntax.comment,
            theme.syntax.string,
            theme.syntax.keyword,
            theme.syntax.number,
            theme.syntax.function,
            theme.syntax.ty,
            theme.syntax.constant,
            theme.syntax.variable,
            theme.syntax.operator,
            theme.syntax.punctuation,
            theme.syntax.tag,
            theme.syntax.attribute,
            theme.syntax.heading,
        ] {
            buf.extend_from_slice(&[c.r(), c.g(), c.b()]);
        }
        seemd_core::text::fnv1a64(&buf)
    };
    if style_cache
        .values()
        .next()
        .map(|e| e.style_key != style_key)
        .unwrap_or(false)
    {
        style_cache.clear();
    }

    // Styling is computed per top-level block (local run lists are small) and
    // cached per block index + block text hash, so an edit re-styles only the
    // block that changed while the layout job itself still covers the whole
    // document.
    let mut all_runs: Vec<Run> = Vec::new();
    let mut cursor = 0usize;
    if let Some(parsed) = parsed {
        for (bi, block) in parsed.blocks.iter().enumerate() {
            let bstart = block.range.start.min(text.len());
            let bend = block.range.end.min(text.len()).max(bstart);
            if bstart > cursor {
                all_runs.push(Run {
                    range: cursor..bstart,
                    style: base.clone(),
                });
            }
            if bstart >= bend {
                cursor = cursor.max(bend);
                continue;
            }
            let block_len = bend - bstart;
            let text_hash = seemd_core::text::fnv1a64(&text.as_bytes()[bstart..bend]);
            if let Some(entry) = style_cache.get(&bi) {
                if entry.text_hash == text_hash
                    && entry.style_key == style_key
                    && entry.block_len == block_len
                {
                    for r in &entry.runs {
                        all_runs.push(Run {
                            range: bstart + r.range.start..bstart + r.range.end,
                            style: r.style.clone(),
                        });
                    }
                    cursor = cursor.max(bend);
                    continue;
                }
            }
            let mut runs = vec![Run {
                range: bstart..bend,
                style: base.clone(),
            }];
            match &block.kind {
                BlockKind::Heading {
                    marker,
                    content,
                    closing,
                    ..
                } => {
                    set_range(&mut runs, marker.clone(), marker_style.clone());
                    set_range(&mut runs, content.clone(), heading_style.clone());
                    if let Some(closing) = closing {
                        set_range(&mut runs, closing.clone(), marker_style.clone());
                    }
                    style_inlines(
                        text,
                        content,
                        &mut runs,
                        &InlineStyles {
                            strong: &strong,
                            emphasis: &emphasis,
                            strike: &strike_style,
                            code: &code_style,
                            link: &link_style,
                            math: &math_style,
                            marker: &marker_style,
                        },
                    );
                }
                BlockKind::Paragraph { content } => {
                    style_inlines(
                        text,
                        content,
                        &mut runs,
                        &InlineStyles {
                            strong: &strong,
                            emphasis: &emphasis,
                            strike: &strike_style,
                            code: &code_style,
                            link: &link_style,
                            math: &math_style,
                            marker: &marker_style,
                        },
                    );
                }
                BlockKind::CodeBlock(cb) => {
                    if let Some(fence) = &cb.fence {
                        set_range(&mut runs, fence.clone(), marker_style.clone());
                    }
                    let key = crate::rich::code_key(cb);
                    let lines = code_cache.entry(key).or_insert_with(|| {
                        std::sync::Arc::new(highlight_code(&text[cb.content.clone()], &cb.info))
                    });
                    let mut offset = cb.content.start;
                    for line in lines.iter() {
                        let mut col = 0usize;
                        for span in line {
                            let len = span.text.len();
                            if len > 0 {
                                let style = RunStyle::new(
                                    mono.clone(),
                                    size,
                                    syntax_color(theme, span.kind),
                                );
                                set_range(&mut runs, offset + col..offset + col + len, style);
                            }
                            col += len;
                        }
                        // Advance past the line content plus its newline.
                        offset = (offset + col).min(cb.content.end);
                        if offset < cb.content.end && text.as_bytes()[offset] == b'\r' {
                            offset += 1;
                        }
                        if offset < cb.content.end && text.as_bytes()[offset] == b'\n' {
                            offset += 1;
                        }
                    }
                }
                BlockKind::MathBlock { content, fence } => {
                    set_range(&mut runs, fence.clone(), marker_style.clone());
                    set_range(&mut runs, content.clone(), math_style.clone());
                }
                BlockKind::FrontMatter(fm) => {
                    let first_line_end = text[fm.range.clone()]
                        .find('\n')
                        .map(|i| fm.range.start + i)
                        .unwrap_or(fm.range.end);
                    set_range(
                        &mut runs,
                        fm.range.start..first_line_end,
                        marker_style.clone(),
                    );
                    let last_line_start = text[fm.range.clone()]
                        .rfind('\n')
                        .map(|i| fm.range.start + i + 1)
                        .unwrap_or(fm.range.start);
                    set_range(
                        &mut runs,
                        last_line_start..fm.range.end,
                        marker_style.clone(),
                    );
                    for entry in &fm.entries {
                        set_range(&mut runs, entry.key_range.clone(), list_marker.clone());
                        set_range(&mut runs, entry.value_range.clone(), muted.clone());
                    }
                }
                BlockKind::Table(table) => {
                    set_range(&mut runs, table.delimiter.clone(), marker_style.clone());
                    for row in std::iter::once(&table.header).chain(table.rows.iter()) {
                        style_table_row_pipes(text, &row.range, &mut runs, &marker_style);
                        for cell in &row.cells {
                            style_inlines(
                                text,
                                &cell.content,
                                &mut runs,
                                &InlineStyles {
                                    strong: &strong,
                                    emphasis: &emphasis,
                                    strike: &strike_style,
                                    code: &code_style,
                                    link: &link_style,
                                    math: &math_style,
                                    marker: &marker_style,
                                },
                            );
                        }
                    }
                }
                BlockKind::BlockQuote { children } => {
                    style_quote_markers(text, &block.range, &mut runs, &quote_marker);
                    for child in children {
                        style_nested_block(
                            text,
                            child,
                            &mut runs,
                            theme,
                            typography,
                            code_cache,
                            &InlineStyles {
                                strong: &strong,
                                emphasis: &emphasis,
                                strike: &strike_style,
                                code: &code_style,
                                link: &link_style,
                                math: &math_style,
                                marker: &marker_style,
                            },
                            &list_marker,
                            &heading_style,
                            &muted,
                        );
                    }
                }
                BlockKind::List(list) => {
                    for item in &list.items {
                        set_range(&mut runs, item.marker.clone(), list_marker.clone());
                        for child in &item.children {
                            style_nested_block(
                                text,
                                child,
                                &mut runs,
                                theme,
                                typography,
                                code_cache,
                                &InlineStyles {
                                    strong: &strong,
                                    emphasis: &emphasis,
                                    strike: &strike_style,
                                    code: &code_style,
                                    link: &link_style,
                                    math: &math_style,
                                    marker: &marker_style,
                                },
                                &list_marker,
                                &heading_style,
                                &muted,
                            );
                        }
                    }
                }
                BlockKind::FootnoteDef {
                    marker, children, ..
                } => {
                    set_range(&mut runs, marker.clone(), list_marker.clone());
                    for child in children {
                        style_nested_block(
                            text,
                            child,
                            &mut runs,
                            theme,
                            typography,
                            code_cache,
                            &InlineStyles {
                                strong: &strong,
                                emphasis: &emphasis,
                                strike: &strike_style,
                                code: &code_style,
                                link: &link_style,
                                math: &math_style,
                                marker: &marker_style,
                            },
                            &list_marker,
                            &heading_style,
                            &muted,
                        );
                    }
                }
                BlockKind::ThematicBreak => {
                    set_range(&mut runs, block.range.clone(), muted.clone());
                }
                BlockKind::HtmlBlock { content } => {
                    set_range(
                        &mut runs,
                        content.clone(),
                        RunStyle::new(mono.clone(), size, syntax_color(theme, TokenKind::Comment)),
                    );
                }
                BlockKind::Unknown { raw } => {
                    let _ = raw;
                }
            }

            // Store relative to the block start and append absolute runs.
            let relative: Vec<Run> = runs
                .iter()
                .map(|r| Run {
                    range: r.range.start.saturating_sub(bstart)..r.range.end.saturating_sub(bstart),
                    style: r.style.clone(),
                })
                .collect();
            if style_cache.len() > parsed.blocks.len() * 2 + 64 {
                style_cache.clear();
            }
            style_cache.insert(
                bi,
                StyleCacheEntry {
                    text_hash,
                    style_key,
                    block_len,
                    runs: relative,
                },
            );
            all_runs.extend(runs);
            cursor = cursor.max(bend);
        }
    }
    if cursor < text.len() {
        all_runs.push(Run {
            range: cursor..text.len(),
            style: base.clone(),
        });
    }
    let runs = all_runs;

    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    for run in runs {
        let s = &text[run.range.clone()];
        if s.is_empty() {
            continue;
        }
        job.append(
            s,
            0.0,
            TextFormat {
                font_id: FontId::new(run.style.size, run.style.family),
                color: run.style.color,
                background: run.style.background,
                underline: run.style.underline,
                strikethrough: run.style.strikethrough,
                line_height: Some(line_height),
                ..Default::default()
            },
        );
    }
    job
}

struct InlineStyles<'a> {
    strong: &'a RunStyle,
    emphasis: &'a RunStyle,
    strike: &'a RunStyle,
    code: &'a RunStyle,
    link: &'a RunStyle,
    math: &'a RunStyle,
    marker: &'a RunStyle,
}

fn style_inlines(text: &str, range: &Range<usize>, runs: &mut Vec<Run>, styles: &InlineStyles) {
    use seemd_core::inline::InlineKind;
    let spans = seemd_core::inline::parse_inlines(text, range);
    for span in spans {
        let r = &span.range;
        if r.end > text.len() || r.start >= r.end {
            continue;
        }
        let raw = &text[r.clone()];
        match &span.kind {
            InlineKind::Strong => {
                if raw.len() >= 4 {
                    set_range(runs, r.start..r.start + 2, styles.marker.clone());
                    set_range(runs, r.start + 2..r.end - 2, styles.strong.clone());
                    set_range(runs, r.end - 2..r.end, styles.marker.clone());
                }
            }
            InlineKind::Emphasis => {
                let m = if raw.starts_with('_') { 1 } else { 1 };
                if raw.len() > 2 * m {
                    set_range(runs, r.start..r.start + m, styles.marker.clone());
                    set_range(runs, r.start + m..r.end - m, styles.emphasis.clone());
                    set_range(runs, r.end - m..r.end, styles.marker.clone());
                }
            }
            InlineKind::Strikethrough => {
                if raw.len() >= 4 {
                    set_range(runs, r.start..r.start + 2, styles.marker.clone());
                    set_range(runs, r.start + 2..r.end - 2, styles.strike.clone());
                    set_range(runs, r.end - 2..r.end, styles.marker.clone());
                }
            }
            InlineKind::Code => {
                let ticks = raw
                    .chars()
                    .take_while(|c| *c == '`')
                    .count()
                    .min(raw.len() / 2);
                if ticks > 0 && r.end - r.start > 2 * ticks {
                    set_range(runs, r.start..r.start + ticks, styles.marker.clone());
                    set_range(runs, r.start + ticks..r.end - ticks, styles.code.clone());
                    set_range(runs, r.end - ticks..r.end, styles.marker.clone());
                }
            }
            InlineKind::Link { .. } => {
                if let Some(close_bracket) = raw.find("](") {
                    set_range(runs, r.start..r.start + 1, styles.marker.clone());
                    set_range(
                        runs,
                        r.start + 1..r.start + close_bracket,
                        styles.link.clone(),
                    );
                    set_range(runs, r.start + close_bracket..r.end, styles.marker.clone());
                } else {
                    set_range(runs, r.clone(), styles.link.clone());
                }
            }
            InlineKind::Image { .. } => {
                if let Some(close_bracket) = raw.find("](") {
                    set_range(runs, r.start..r.start + 2, styles.marker.clone());
                    set_range(
                        runs,
                        r.start + 2..r.start + close_bracket,
                        styles.link.clone(),
                    );
                    set_range(runs, r.start + close_bracket..r.end, styles.marker.clone());
                } else {
                    set_range(runs, r.clone(), styles.link.clone());
                }
            }
            InlineKind::InlineMath | InlineKind::DisplayMath => {
                set_range(runs, r.clone(), styles.math.clone());
            }
            InlineKind::FootnoteRef(_) => {
                set_range(runs, r.clone(), styles.link.clone());
            }
            InlineKind::Html => {
                set_range(runs, r.clone(), styles.marker.clone());
            }
            InlineKind::Text | InlineKind::SoftBreak | InlineKind::HardBreak => {}
        }
    }
}

fn style_table_row_pipes(text: &str, range: &Range<usize>, runs: &mut Vec<Run>, style: &RunStyle) {
    let raw = &text[range.clone()];
    let mut escaped = false;
    for (i, b) in raw.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
        } else if b == b'|' {
            set_range(runs, range.start + i..range.start + i + 1, style.clone());
        }
    }
}

fn style_quote_markers(text: &str, range: &Range<usize>, runs: &mut Vec<Run>, style: &RunStyle) {
    let mut pos = range.start;
    while pos < range.end {
        if let Some((s, e)) = seemd_core::edit::quote_prefix_at(text, pos) {
            if e <= range.end {
                set_range(runs, s..e, style.clone());
            }
        }
        match text[pos..].find('\n') {
            Some(i) => pos += i + 1,
            None => break,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn style_nested_block(
    text: &str,
    block: &seemd_core::markdown::Block,
    runs: &mut Vec<Run>,
    theme: &Theme,
    typography: &TypographySettings,
    code_cache: &mut crate::rich::CodeCache,
    styles: &InlineStyles,
    list_marker: &RunStyle,
    heading_style: &RunStyle,
    muted: &RunStyle,
) {
    let p = &theme.palette;
    let size = typography.source_font_size;
    let mono = fonts::mono();
    match &block.kind {
        BlockKind::Paragraph { content } => style_inlines(text, content, runs, styles),
        BlockKind::Heading {
            marker,
            content,
            closing,
            ..
        } => {
            set_range(runs, marker.clone(), muted.clone());
            set_range(runs, content.clone(), heading_style.clone());
            if let Some(c) = closing {
                set_range(runs, c.clone(), muted.clone());
            }
            style_inlines(text, content, runs, styles);
        }
        BlockKind::CodeBlock(cb) => {
            if let Some(fence) = &cb.fence {
                set_range(runs, fence.clone(), muted.clone());
            }
            let key = crate::rich::code_key(cb);
            let lines = code_cache.entry(key).or_insert_with(|| {
                std::sync::Arc::new(highlight_code(&text[cb.content.clone()], &cb.info))
            });
            let mut offset = cb.content.start;
            for line in lines.iter() {
                let mut col = 0usize;
                for span in line {
                    let len = span.text.len();
                    if len > 0 {
                        let style =
                            RunStyle::new(mono.clone(), size, syntax_color(theme, span.kind));
                        set_range(runs, offset + col..offset + col + len, style);
                    }
                    col += len;
                }
                offset = (offset + col).min(cb.content.end);
                if offset < cb.content.end && text.as_bytes()[offset] == b'\r' {
                    offset += 1;
                }
                if offset < cb.content.end && text.as_bytes()[offset] == b'\n' {
                    offset += 1;
                }
            }
        }
        BlockKind::List(list) => {
            for item in &list.items {
                set_range(runs, item.marker.clone(), list_marker.clone());
                for child in &item.children {
                    style_nested_block(
                        text,
                        child,
                        runs,
                        theme,
                        typography,
                        code_cache,
                        styles,
                        list_marker,
                        heading_style,
                        muted,
                    );
                }
            }
        }
        BlockKind::BlockQuote { children } => {
            style_quote_markers(text, &block.range, runs, muted);
            for child in children {
                style_nested_block(
                    text,
                    child,
                    runs,
                    theme,
                    typography,
                    code_cache,
                    styles,
                    list_marker,
                    heading_style,
                    muted,
                );
            }
        }
        BlockKind::Table(table) => {
            set_range(runs, table.delimiter.clone(), muted.clone());
            for row in std::iter::once(&table.header).chain(table.rows.iter()) {
                style_table_row_pipes(text, &row.range, runs, muted);
                for cell in &row.cells {
                    style_inlines(text, &cell.content, runs, styles);
                }
            }
        }
        BlockKind::ThematicBreak => set_range(runs, block.range.clone(), muted.clone()),
        BlockKind::HtmlBlock { content } => {
            set_range(
                runs,
                content.clone(),
                RunStyle::new(mono.clone(), size, syntax_color(theme, TokenKind::Comment)),
            );
        }
        BlockKind::FootnoteDef {
            marker, children, ..
        } => {
            set_range(runs, marker.clone(), list_marker.clone());
            for child in children {
                style_nested_block(
                    text,
                    child,
                    runs,
                    theme,
                    typography,
                    code_cache,
                    styles,
                    list_marker,
                    heading_style,
                    muted,
                );
            }
        }
        BlockKind::MathBlock { content, fence } => {
            set_range(runs, fence.clone(), muted.clone());
            set_range(runs, content.clone(), styles.math.clone());
        }
        _ => {}
    }
    let _ = p;
}

fn char_index_to_byte(s: &str, char_index: usize) -> usize {
    if char_index == 0 {
        return 0;
    }
    if s.is_ascii() {
        return char_index.min(s.len());
    }
    s.char_indices()
        .nth(char_index)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

fn byte_to_char_index(s: &str, byte: usize) -> usize {
    let byte = seemd_core::text::floor_char_boundary(s, byte.min(s.len()));
    if s.is_ascii() {
        byte
    } else {
        s[..byte].chars().count()
    }
}

/// Render the source editor pane.
pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    sync: &mut SyncState,
    parse_service: &ParseService,
) {
    doc.sync_source_mirror();
    let p = &theme.palette;
    let pane_rect = ui.max_rect();
    ui.painter().rect_filled(pane_rect, 0.0, p.bg_editor);

    if let Some(byte) = sync.take_pending(ViewKind::Source) {
        doc.source.scroll_to_byte = Some(byte);
    }

    let size = typography.source_font_size;
    let line_height = size * 1.62;
    let pane_width = ui.available_width();
    let col_width = (pane_width - 72.0).clamp(240.0, 1120.0);
    let left_margin = ((pane_width - col_width) * 0.5).max(20.0);

    // Programmatic scroll target, computed from last frame's galley.
    let mut applied_target = false;
    let mut target_offset: Option<f32> = None;
    if let Some(byte) = doc.source.scroll_to_byte.take() {
        if let (Some(galley), Some(viewport)) =
            (doc.source.last_galley.clone(), doc.source.viewport)
        {
            if doc.source.galley_rev == doc.source.mirror_rev {
                let char_idx =
                    byte_to_char_index(&doc.source.mirror, byte.min(doc.source.mirror.len()));
                let pos = galley.pos_from_cursor(CCursor::new(char_idx));
                let galley_top_in_content =
                    doc.source.last_scroll_offset + (doc.source.galley_pos.y - viewport.top());
                let y = galley_top_in_content + pos.min.y - 10.0;
                target_offset = Some(y.max(0.0));
                applied_target = true;
            }
        }
    }

    let gutter_w = if typography.source_line_numbers {
        let digits = doc.source.line_count.max(1).to_string().len().max(2);
        (digits as f32 * size * 0.62 + 26.0).max(46.0)
    } else {
        0.0
    };
    let wrap_width = if typography.source_wrap {
        (col_width - gutter_w - 8.0).max(120.0)
    } else {
        f32::INFINITY
    };

    let scroll_id = egui::Id::new(("source-scroll", doc.doc.id));
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    if let Some(y) = target_offset {
        scroll = scroll.vertical_scroll_offset(y);
    }

    let want_focus = std::mem::take(&mut doc.source.focus_requested);
    let parsed_opt = if doc.parsed_is_current() {
        Some(doc.parsed.clone())
    } else {
        None
    };

    let output = scroll.show(ui, |ui| {
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_editor);
        let inner = ui
            .horizontal_top(|ui| {
                ui.add_space(left_margin);
                ui.vertical(|ui| {
                    ui.set_width(col_width);
                    ui.add_space(18.0);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.add_space(gutter_w);
                        let mirror = &mut doc.source.mirror;
                        let code_cache = &mut doc.source.code_cache;
                        let style_cache = &mut doc.source.style_cache;
                        let galley_cache = &mut doc.source.galley_cache;
                        let parsed_rev_key = parsed_opt
                            .as_ref()
                            .map(|_| doc.parsed_rev)
                            .unwrap_or(u64::MAX);
                        let dark_key = theme.is_dark();
                        let mut layouter = |ui: &Ui,
                                            buf: &dyn egui::TextBuffer,
                                            wrap_width: f32|
                         -> Arc<egui::Galley> {
                            let text = buf.as_str();
                            let text_hash = seemd_core::text::fnv1a64(text.as_bytes());
                            let wrap_bits = wrap_width.to_bits();
                            let size_bits = typography.source_font_size.to_bits();
                            if let Some(c) = galley_cache.as_ref() {
                                if c.text_hash == text_hash
                                    && c.wrap_bits == wrap_bits
                                    && c.size_bits == size_bits
                                    && c.parsed_rev == parsed_rev_key
                                    && c.dark == dark_key
                                {
                                    return Arc::clone(&c.galley);
                                }
                            }
                            let job = build_markdown_job(
                                text,
                                parsed_opt.as_deref(),
                                theme,
                                typography,
                                code_cache,
                                style_cache,
                                wrap_width,
                            );
                            let galley = ui.fonts_mut(|f| f.layout_job(job));
                            *galley_cache = Some(crate::doc::SourceGalleyCache {
                                text_hash,
                                wrap_bits,
                                size_bits,
                                parsed_rev: parsed_rev_key,
                                dark: dark_key,
                                galley: Arc::clone(&galley),
                            });
                            galley
                        };
                        let editor_id = egui::Id::new(("source-editor", doc.doc.id));
                        let edit = egui::TextEdit::multiline(mirror)
                            .id(editor_id)
                            .frame(egui::Frame::NONE)
                            .margin(egui::Margin::symmetric(6, 0))
                            .desired_width(if typography.source_wrap {
                                wrap_width
                            } else {
                                col_width - gutter_w
                            })
                            .desired_rows(1)
                            .lock_focus(true)
                            .layouter(&mut layouter);
                        let out = edit.show(ui);
                        if want_focus {
                            out.response.request_focus();
                        }
                        out
                    })
                    .inner
                })
                .inner
            })
            .inner;
        ui.add_space(60.0);
        inner
    });

    let edit_out = output.inner;
    let viewport = output.inner_rect;
    let offset = output.state.offset();
    let galley = edit_out.galley.clone();
    let galley_pos = edit_out.galley_pos;

    // Commit edits made through egui's TextEdit as a minimal transaction.
    let response_changed = edit_out.response.changed();
    let mut structure_changed = false;
    if response_changed {
        let old = doc.doc.text();
        let new = doc.source.mirror.clone();
        if let Some(diff) = Transaction::minimal_diff(&old, &new) {
            let inserted_chars = diff.text.chars().count();
            let replaced_chars = old
                .get(diff.start..diff.end)
                .map(|s| s.chars().count())
                .unwrap_or(0);
            let (label, merge_key) =
                if diff.start == diff.end && inserted_chars == 1 && !diff.text.contains('\n') {
                    ("Typing", Some("typing"))
                } else if diff.text.is_empty() && replaced_chars == 1 {
                    ("Delete", Some("backspace"))
                } else if diff.text.is_empty() && replaced_chars > 0 {
                    ("Delete", None)
                } else if inserted_chars > 1 && replaced_chars == 0 {
                    ("Insert", None)
                } else {
                    ("Edit", None)
                };
            let mut tx = Transaction::new(label).edit(diff);
            if let Some(key) = merge_key {
                tx = tx.merge_key(key);
            }
            match doc.doc.apply(tx) {
                Ok(_) => {
                    doc.source.mirror_rev = doc.doc.revision();
                    crate::rich::trim_code_cache(
                        &mut doc.source.code_cache,
                        doc.parsed.blocks.len(),
                    );
                    doc.source.line_starts = line_starts(&doc.source.mirror);
                    doc.source.line_count = doc.source.line_starts.len().max(1);
                    doc.refresh_parse(parse_service);
                    structure_changed = true;
                }
                Err(err) => {
                    log::warn!("source edit rejected: {err}");
                    let mut text = String::new();
                    doc.doc.write_to(&mut text);
                    doc.source.mirror = text;
                    doc.source.mirror_rev = doc.doc.revision();
                }
            }
        }
    }

    // Cursor position in bytes.
    if let Some(range) = &edit_out.cursor_range {
        let idx = range.primary.index.0;
        doc.source.cursor = char_index_to_byte(&doc.source.mirror, idx);
    }

    doc.source.last_galley = Some(galley.clone());
    doc.source.galley_pos = galley_pos;
    doc.source.galley_rev = doc.source.mirror_rev;
    doc.source.viewport = Some(viewport);

    // Visible byte range.
    let top_local_y = (viewport.top() + offset.y - galley_pos.y).max(0.0);
    let bottom_local_y = (viewport.bottom() + offset.y - galley_pos.y).max(0.0);
    let top_char = galley
        .cursor_from_pos(Vec2::new(0.0, top_local_y + 1.0))
        .index
        .0;
    let bottom_char = galley
        .cursor_from_pos(Vec2::new(0.0, bottom_local_y - 1.0))
        .index
        .0;
    let top_byte = char_index_to_byte(&doc.source.mirror, top_char);
    let bottom_byte = char_index_to_byte(&doc.source.mirror, bottom_char);

    // Paint line numbers and the active-line tint behind the gutter.
    let clip = viewport.intersect(pane_rect);
    let painter = ui.painter().with_clip_rect(clip);
    let cursor_line = line_of_offset(
        &doc.source.line_starts,
        doc.source.cursor.min(doc.source.mirror.len()),
    );
    if typography.source_line_numbers {
        let first_line = line_of_offset(&doc.source.line_starts, top_byte);
        let last_line = (line_of_offset(&doc.source.line_starts, bottom_byte) + 1)
            .min(doc.source.line_starts.len().saturating_sub(1));
        let number_color = p.text_tertiary;
        let current_color = p.accent_text;
        let font = FontId::new(size - 2.5, fonts::mono());
        for line in first_line..=last_line {
            let line_start = doc
                .source
                .line_starts
                .get(line)
                .copied()
                .unwrap_or(doc.source.mirror.len());
            let char_idx = byte_to_char_index(&doc.source.mirror, line_start);
            let pos = galley.pos_from_cursor(CCursor::new(char_idx));
            let y = galley_pos.y + pos.min.y;
            if y + line_height < viewport.top() || y > viewport.bottom() {
                continue;
            }
            let active = line == cursor_line && edit_out.response.has_focus();
            let galley_num = painter.layout_no_wrap(
                format!("{}", line + 1),
                font.clone(),
                if active { current_color } else { number_color },
            );
            let x = galley_pos.x - 14.0 - galley_num.size().x;
            painter.galley(
                Pos2::new(x, y + (line_height - galley_num.size().y) * 0.5),
                galley_num,
                number_color,
            );
            if active {
                let row_h = pos.max.y.max(line_height);
                painter.rect_filled(
                    Rect::from_min_size(
                        Pos2::new(galley_pos.x - gutter_w + 6.0, y),
                        Vec2::new(col_width - gutter_w - 12.0, row_h),
                    ),
                    theme.radius(3),
                    crate::widgets::with_alpha(p.accent, 0x0C),
                );
            }
        }
    }

    // Report scroll position to the sync controller unless this frame's scroll
    // was programmatic or caused by typing.
    let scroll_delta = (offset.y - doc.source.last_scroll_offset).abs();
    if !applied_target && !structure_changed && scroll_delta > 0.75 {
        sync.report(ViewKind::Source, top_byte);
    }
    doc.source.last_scroll_offset = offset.y;
    doc.source.top_byte = top_byte;
}

/// Compute the column width used for the source editor (exposed for tests).
pub fn column_width(available: f32) -> f32 {
    (available - 72.0).clamp(240.0, 1120.0)
}

/// Unused placeholder to keep Align imported for future gutter work.
#[allow(dead_code)]
fn _align_marker() -> Align {
    Align::LEFT
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ResolvedTheme, Theme, TypographySettings};

    fn build(text: &str, cache: &mut StyleCache, code: &mut crate::rich::CodeCache) -> LayoutJob {
        let theme = Theme::new(ResolvedTheme::Light);
        let typo = TypographySettings::default();
        let parsed = seemd_core::parse_markdown(text);
        build_markdown_job(text, Some(&parsed), &theme, &typo, code, cache, 700.0)
    }

    #[test]
    fn style_cache_matches_fresh_build_after_edits() {
        let text1 = "# Title\n\nIntro with **bold** and `code`.\n\n- item one\n- item two\n\n```rust\nfn main() {}\n```\n\n> quote\n";
        let mut cache = StyleCache::new();
        let mut code = crate::rich::CodeCache::new();
        let a = build(text1, &mut cache, &mut code);
        assert!(!cache.is_empty());

        // Edit the first paragraph: the title, list, code and quote are reused
        // from cache; the resulting job must equal one built from scratch.
        let text2 = text1.replace("Intro with", "A changed intro with");
        let cached = build(&text2, &mut cache, &mut code);
        let mut fresh_cache = StyleCache::new();
        let mut fresh_code = crate::rich::CodeCache::new();
        let fresh = build(&text2, &mut fresh_cache, &mut fresh_code);
        assert_eq!(format!("{cached:?}"), format!("{fresh:?}"));

        // Shifting block positions (insert a new block at the top) must also
        // produce the same job as a fresh build.
        let text3 = format!("## New heading\n\n{text2}");
        let cached = build(&text3, &mut cache, &mut code);
        let mut fresh_cache = StyleCache::new();
        let fresh = build(&text3, &mut fresh_cache, &mut fresh_code);
        assert_eq!(format!("{cached:?}"), format!("{fresh:?}"));

        // Undoing back to the original text.
        let cached = build(text1, &mut cache, &mut code);
        assert_eq!(format!("{cached:?}"), format!("{a:?}"));
    }

    #[test]
    fn style_cache_is_invalidated_by_theme_and_font_size() {
        let text = "# Title\n\nParagraph with **bold**.\n";
        let mut cache = StyleCache::new();
        let mut code = crate::rich::CodeCache::new();
        let _ = build(text, &mut cache, &mut code);
        let first_key = cache.values().next().unwrap().style_key;
        // A different font size must replace the cached entries.
        let theme = Theme::new(ResolvedTheme::Light);
        let mut typo = TypographySettings::default();
        typo.source_font_size += 2.0;
        let parsed = seemd_core::parse_markdown(text);
        let _ = build_markdown_job(
            text,
            Some(&parsed),
            &theme,
            &typo,
            &mut code,
            &mut cache,
            700.0,
        );
        assert_ne!(cache.values().next().unwrap().style_key, first_key);
        // A different theme set (dark) too.
        let dark = Theme::new(ResolvedTheme::Dark);
        let _ = build_markdown_job(
            text,
            Some(&parsed),
            &dark,
            &TypographySettings::default(),
            &mut code,
            &mut cache,
            700.0,
        );
        assert!(cache.values().next().unwrap().style_key != first_key);
    }
}
