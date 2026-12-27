//! Inline Markdown spans with exact source ranges, built on `pulldown-cmark`.
//!
//! The block model in [`crate::markdown`] is authoritative; this module
//! provides a lightweight inline layer used for syntax highlighting, rich
//! rendering and contextual formatting in the editor views.

use std::ops::Range;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// A recognised inline construct and the full source range it occupies
/// (including its Markdown delimiters).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineSpan {
    pub range: Range<usize>,
    pub kind: InlineKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineKind {
    Text,
    Code,
    Strong,
    Emphasis,
    Strikethrough,
    Link { dest: String, title: String },
    Image { dest: String, title: String },
    InlineMath,
    DisplayMath,
    FootnoteRef(String),
    Html,
    SoftBreak,
    HardBreak,
}

impl InlineKind {
    pub fn is_emphasis_like(&self) -> bool {
        matches!(
            self,
            InlineKind::Strong | InlineKind::Emphasis | InlineKind::Strikethrough
        )
    }
}

pub fn inline_options() -> Options {
    Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_MATH
        | Options::ENABLE_TABLES
}

/// Parse inline spans inside `text[range]`; returned ranges are absolute byte
/// offsets into `text`.
pub fn parse_inlines(text: &str, range: &Range<usize>) -> Vec<InlineSpan> {
    let start = range.start.min(text.len());
    let end = range.end.min(text.len()).max(start);
    if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return Vec::new();
    }
    let sub = &text[start..end];
    let parser = Parser::new_ext(sub, inline_options()).into_offset_iter();
    let mut spans = Vec::new();
    let mut stack: Vec<(InlineKind, usize)> = Vec::new();
    for (event, r) in parser {
        let abs = (start + r.start).min(end)..(start + r.end).min(end);
        match event {
            Event::Start(tag) => {
                let kind = match tag {
                    Tag::Strong => Some(InlineKind::Strong),
                    Tag::Emphasis => Some(InlineKind::Emphasis),
                    Tag::Strikethrough => Some(InlineKind::Strikethrough),
                    Tag::Link {
                        dest_url, title, ..
                    } => Some(InlineKind::Link {
                        dest: dest_url.to_string(),
                        title: title.to_string(),
                    }),
                    Tag::Image {
                        dest_url, title, ..
                    } => Some(InlineKind::Image {
                        dest: dest_url.to_string(),
                        title: title.to_string(),
                    }),
                    _ => None,
                };
                if let Some(kind) = kind {
                    stack.push((kind, abs.start));
                }
            }
            Event::End(_) => {
                if let Some((kind, s)) = stack.pop() {
                    if abs.end > s {
                        spans.push(InlineSpan {
                            range: s..abs.end.max(s),
                            kind,
                        });
                    }
                }
            }
            Event::Code(_) => spans.push(InlineSpan {
                range: abs,
                kind: InlineKind::Code,
            }),
            Event::InlineMath(_) => spans.push(InlineSpan {
                range: abs,
                kind: InlineKind::InlineMath,
            }),
            Event::DisplayMath(_) => spans.push(InlineSpan {
                range: abs,
                kind: InlineKind::DisplayMath,
            }),
            Event::FootnoteReference(label) => spans.push(InlineSpan {
                range: abs,
                kind: InlineKind::FootnoteRef(label.to_string()),
            }),
            Event::InlineHtml(_) => spans.push(InlineSpan {
                range: abs,
                kind: InlineKind::Html,
            }),
            Event::Text(_) => {
                if abs.end > abs.start {
                    spans.push(InlineSpan {
                        range: abs,
                        kind: InlineKind::Text,
                    });
                }
            }
            Event::SoftBreak => {
                if abs.end > abs.start {
                    spans.push(InlineSpan {
                        range: abs,
                        kind: InlineKind::SoftBreak,
                    });
                }
            }
            Event::HardBreak if abs.end > abs.start => {
                spans.push(InlineSpan {
                    range: abs,
                    kind: InlineKind::HardBreak,
                });
            }
            _ => {}
        }
    }
    spans.sort_by_key(|s| (s.range.start, std::cmp::Reverse(s.range.end)));
    spans
}

/// Render inline Markdown to plain text (markup removed).
pub fn plain_text(md: &str) -> String {
    let parser = Parser::new_ext(md, inline_options());
    let mut out = String::with_capacity(md.len());
    let mut in_image_alt = 0usize;
    for event in parser {
        match event {
            Event::Start(Tag::Image { .. }) => in_image_alt += 1,
            Event::End(TagEnd::Image) => in_image_alt = in_image_alt.saturating_sub(1),
            Event::Text(t) | Event::Code(t) => {
                let _ = in_image_alt;
                out.push_str(&t);
            }
            Event::InlineMath(t) | Event::DisplayMath(t) => out.push_str(&t),
            Event::SoftBreak | Event::HardBreak => out.push(' '),
            Event::FootnoteReference(label) => {
                out.push('[');
                out.push_str(&label);
                out.push(']');
            }
            Event::Rule => out.push('\n'),
            _ => {}
        }
    }
    out
}

/// Returns true if `range` lies entirely inside any emphasis-like span in
/// `spans`.
pub fn inside_emphasis(
    spans: &[InlineSpan],
    range: &Range<usize>,
    kind: fn(&InlineKind) -> bool,
) -> bool {
    spans
        .iter()
        .any(|s| kind(&s.kind) && s.range.start <= range.start && s.range.end >= range.end)
}

/// Toggle a symmetric inline delimiter (e.g. `**`) around `range` inside
/// `text`, returning the replacement edit `(start, end, new_text)` in `text`
/// coordinates. Handles existing delimiters directly around the selection and
/// whitespace padding.
pub fn toggle_inline_marker(
    text: &str,
    range: &Range<usize>,
    marker: &str,
) -> Option<(usize, usize, String)> {
    let start = range.start;
    let end = range.end;
    if start > end || end > text.len() {
        return None;
    }
    if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
        return None;
    }
    let mlen = marker.len();
    // Case 1: selection already wrapped: **text** with selection inside.
    if start >= mlen
        && end + mlen <= text.len()
        && &text[start - mlen..start] == marker
        && &text[end..end + mlen] == marker
    {
        let mut new_text = String::with_capacity(end - start);
        new_text.push_str(&text[start..end]);
        return Some((start - mlen, end + mlen, new_text));
    }
    // Case 2: selection includes the markers: **text** selected entirely.
    if end - start >= 2 * mlen
        && text[start..start + mlen] == *marker
        && text[end - mlen..end] == *marker
    {
        return Some((start, end, text[start + mlen..end - mlen].to_string()));
    }
    // Case 3: wrap the selection, moving surrounding whitespace outside.
    let sel = &text[start..end];
    if sel.is_empty() {
        // Insert marker pair with the caret between them.
        return Some((start, end, format!("{marker}{marker}")));
    }
    let trimmed_start_len = sel.len() - sel.trim_start().len();
    let trimmed = sel.trim();
    if trimmed.is_empty() {
        return Some((start, end, format!("{marker}{sel}{marker}")));
    }
    let lead = &sel[..trimmed_start_len];
    let trail = &sel[trimmed_start_len + trimmed.len()..];
    Some((
        start,
        end,
        format!("{lead}{marker}{trimmed}{marker}{trail}"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_inline_spans_with_absolute_ranges() {
        let text = "intro **bold** and *em* and `code` and [link](https://example.com)";
        let spans = parse_inlines(text, &(0..text.len()));
        let bold = spans.iter().find(|s| s.kind == InlineKind::Strong).unwrap();
        assert_eq!(&text[bold.range.clone()], "**bold**");
        let em = spans
            .iter()
            .find(|s| s.kind == InlineKind::Emphasis)
            .unwrap();
        assert_eq!(&text[em.range.clone()], "*em*");
        let code = spans.iter().find(|s| s.kind == InlineKind::Code).unwrap();
        assert_eq!(&text[code.range.clone()], "`code`");
        let link = spans
            .iter()
            .find(|s| matches!(s.kind, InlineKind::Link { .. }))
            .unwrap();
        assert_eq!(&text[link.range.clone()], "[link](https://example.com)");
        if let InlineKind::Link { dest, .. } = &link.kind {
            assert_eq!(dest, "https://example.com");
        }
    }

    #[test]
    fn parses_math_strikethrough_footnotes() {
        let text = "~~gone~~ $x^2$ and note[^a]\n\n[^a]: the note";
        let spans = parse_inlines(text, &(0..text.len()));
        assert!(spans.iter().any(|s| s.kind == InlineKind::Strikethrough));
        let math = spans
            .iter()
            .find(|s| s.kind == InlineKind::InlineMath)
            .unwrap();
        assert_eq!(&text[math.range.clone()], "$x^2$");
        assert!(spans
            .iter()
            .any(|s| matches!(&s.kind, InlineKind::FootnoteRef(l) if l == "a")));
    }

    #[test]
    fn plain_text_strips_markers() {
        assert_eq!(
            plain_text("Hello **bold** *em* `code` [link](https://x.y) ~~gone~~"),
            "Hello bold em code link gone"
        );
    }

    #[test]
    fn toggle_marker_wraps_and_unwraps() {
        let text = "hello world";
        let (s, e, new) = toggle_inline_marker(text, &(6..11), "**").unwrap();
        assert_eq!((s, e, new.as_str()), (6, 11, "**world**"));
        let wrapped = "hello **world**";
        let (s, e, new) = toggle_inline_marker(wrapped, &(8..13), "**").unwrap();
        assert_eq!((s, e, new.as_str()), (6, 15, "world"));
        let (s, e, new) = toggle_inline_marker(wrapped, &(6..15), "**").unwrap();
        assert_eq!((s, e, new.as_str()), (6, 15, "world"));
    }

    #[test]
    fn toggle_marker_keeps_whitespace_outside() {
        let text = "say hello world now";
        let (s, e, new) = toggle_inline_marker(text, &(3..10), "*").unwrap();
        assert_eq!((s, e, new.as_str()), (3, 10, " *hello* "));
    }
}
