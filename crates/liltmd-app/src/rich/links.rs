//! Preview-only clickable Markdown links: destination safety, label glyph
//! hit-testing and hover/click handling.

use std::ops::Range;

use eframe::egui::{self, CursorIcon, Event, Galley, Pos2, Response, Ui};

/// A link label's rendered character ranges in the laid-out galley.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InlineLink {
    pub dest: String,
    pub title: String,
    pub chars: Vec<Range<usize>>,
}

/// What a Markdown link destination is allowed to do in Preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkAction {
    External(String),
    Fragment(String),
    RelativeMarkdown {
        path: String,
        fragment: Option<String>,
    },
    Unsupported,
}

impl LinkAction {
    pub(crate) fn is_actionable(&self) -> bool {
        !matches!(self, Self::Unsupported)
    }
}

pub(crate) fn classify(dest: &str) -> LinkAction {
    let dest = dest.trim();
    if dest.is_empty()
        || dest.contains('\\')
        || dest.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return LinkAction::Unsupported;
    }
    if let Some(fragment) = dest.strip_prefix('#') {
        return LinkAction::Fragment(percent_decode(fragment));
    }
    if let Some(rest) = scheme_rest(dest, "http://").or_else(|| scheme_rest(dest, "https://")) {
        return if valid_http(rest) {
            LinkAction::External(dest.to_string())
        } else {
            LinkAction::Unsupported
        };
    }
    if let Some(rest) = scheme_rest(dest, "mailto:") {
        return if valid_mailto(rest) {
            LinkAction::External(dest.to_string())
        } else {
            LinkAction::Unsupported
        };
    }
    if let Some(rest) = scheme_rest(dest, "file:///") {
        // Only local media, never an authority, UNC path or arbitrary program.
        let path = percent_decode(rest);
        let local = match path.as_bytes() {
            [drive, b':', b'/', ..] if drive.is_ascii_alphabetic() => &path[3..],
            _ => &path,
        };
        return if safe_path(local)
            && matches!(
                extension(local).as_str(),
                "gif" | "png" | "jpg" | "jpeg" | "webp" | "mp4" | "webm"
            ) {
            LinkAction::External(dest.to_owned())
        } else {
            LinkAction::Unsupported
        };
    }
    let (path, fragment) = dest
        .split_once('#')
        .map_or((dest, None), |(path, fragment)| {
            (path, Some(percent_decode(fragment)))
        });
    let path = percent_decode(path);
    let path = path.strip_prefix("./").unwrap_or(&path);
    if safe_path(path)
        && matches!(
            extension(path).as_str(),
            "md" | "markdown" | "mkd" | "mdown"
        )
    {
        return LinkAction::RelativeMarkdown {
            path: path.to_owned(),
            fragment,
        };
    }
    LinkAction::Unsupported
}

fn extension(path: &str) -> String {
    std::path::Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

// Check after decoding so escaped separators and parent components can't
// change the base directory or introduce a scheme, drive or data stream.
fn safe_path(path: &str) -> bool {
    !path.contains(['\\', ':', '?', '#', '%', '|'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !part.trim_end_matches(['.', ' ']).is_empty())
}

fn scheme_rest<'a>(dest: &'a str, scheme: &str) -> Option<&'a str> {
    let prefix = dest.get(..scheme.len())?;
    prefix
        .eq_ignore_ascii_case(scheme)
        .then(|| &dest[scheme.len()..])
}

fn valid_http(rest: &str) -> bool {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return false;
    }
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    if host_port.is_empty() || host_port.contains('\\') {
        return false;
    }
    let host = if let Some(inner) = host_port.strip_prefix('[') {
        let Some((host, _)) = inner.split_once(']') else {
            return false;
        };
        host
    } else {
        host_port.split(':').next().unwrap_or("")
    };
    !host.trim_matches('.').is_empty()
}

fn valid_mailto(rest: &str) -> bool {
    let address = rest.split('?').next().unwrap_or("");
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    !local.is_empty() && !domain.is_empty()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push((high << 4) | low);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Index of the link whose label glyph contains `pointer`.
pub(crate) fn link_at(
    galley: &Galley,
    origin: Pos2,
    pointer: Pos2,
    links: &[InlineLink],
) -> Option<usize> {
    if links.is_empty() {
        return None;
    }
    let mut char_index = 0usize;
    for row in &galley.rows {
        let row_origin = origin + row.pos.to_vec2();
        let glyphs = row.glyphs.len();
        let row_bottom = row_origin.y + row.size.y.max(1.0);
        if pointer.y >= row_origin.y && pointer.y <= row_bottom {
            for (offset, glyph) in row.glyphs.iter().enumerate() {
                let index = char_index + offset;
                let Some(link) = links
                    .iter()
                    .position(|link| link.chars.iter().any(|r| r.contains(&index)))
                else {
                    continue;
                };
                let rect = glyph.logical_rect().translate(row_origin.to_vec2());
                if rect.contains(pointer) {
                    return Some(link);
                }
            }
        }
        char_index += glyphs + usize::from(row.ends_with_newline);
    }
    None
}

/// Handle pointer hover, destination tooltip and click activation for the
/// Preview label rendered at `origin`. Returns the destination to launch.
pub(crate) fn interact(
    ui: &Ui,
    response: &Response,
    origin: Pos2,
    galley: &Galley,
    links: &[InlineLink],
) -> Option<String> {
    if links.is_empty() {
        return None;
    }
    let shift = shift_held(ui);
    let press_id = response.id.with("liltmd-preview-link-press");
    let (pressed, down, pointer, press_origin) = ui.input(|i| {
        (
            i.pointer.primary_pressed(),
            i.pointer.primary_down(),
            i.pointer.interact_pos(),
            i.pointer.press_origin(),
        )
    });
    let actionable_at = |pos: Pos2| -> Option<usize> {
        if !ui.clip_rect().contains(pos) {
            return None;
        }
        link_at(galley, origin, pos, links)
    };
    if pressed && !shift && (response.hovered() || response.is_pointer_button_down_on()) {
        let hit = press_origin.or(pointer).and_then(&actionable_at);
        ui.ctx().data_mut(|d| d.insert_temp(press_id, hit));
    }
    let hovered = if shift || down {
        None
    } else {
        pointer
            .filter(|_| response.hovered() || response.contains_pointer())
            .and_then(&actionable_at)
    };
    if let Some(index) = hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        let link = &links[index];
        let mut tip = response.clone();
        tip.id = response.id.with(("liltmd-preview-link-tip", index));
        let text = if link.title.trim().is_empty() {
            link.dest.clone()
        } else {
            format!("{}\n{}", link.title.trim(), link.dest)
        };
        egui::Tooltip::for_enabled(&tip)
            .at_pointer()
            .gap(12.0)
            .show(|ui| {
                ui.set_max_width(ui.spacing().tooltip_width);
                ui.add(egui::widgets::Label::new(text));
            });
    }
    if response.clicked_by(egui::PointerButton::Primary)
        && !shift
        && !response.dragged()
        && !response.drag_stopped()
    {
        let pressed_link = ui
            .ctx()
            .data_mut(|d| d.remove_temp::<Option<usize>>(press_id))
            .flatten();
        let released_link = pointer.and_then(&actionable_at);
        if let Some(index) = released_link.filter(|index| Some(*index) == pressed_link) {
            return Some(links[index].dest.clone());
        }
    }
    None
}

fn shift_held(ui: &Ui) -> bool {
    ui.input(|i| {
        i.modifiers.shift
            || i.events.iter().any(|event| match event {
                Event::ModifiersChanged(modifiers) => modifiers.shift,
                Event::PointerButton { modifiers, .. } => modifiers.shift,
                Event::Key { modifiers, .. } => modifiers.shift,
                _ => false,
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classification_only_allows_safe_targets() {
        assert!(matches!(
            classify("https://example.com/a"),
            LinkAction::External(_)
        ));
        assert!(matches!(
            classify("HTTP://example.com"),
            LinkAction::External(_)
        ));
        assert!(matches!(
            classify("mailto:me@example.com"),
            LinkAction::External(_)
        ));
        assert!(matches!(classify("#my-heading"), LinkAction::Fragment(_)));
        assert!(classify("notes.md#part").is_actionable());
        assert!(classify("docs/notes.markdown").is_actionable());
        for bad in [
            "../secret.md",
            "%2e%2e/secret.md",
            "%2f%2fserver/share/docs.md",
            "file://server/share/clip.png",
            "file:////server/share/clip.png",
            "file:///%5c%5cserver/share/clip.png",
            "file:///%2fserver/share/clip.png",
            "file:///N:/demo.exe%00.png",
            "file:///N:/demo.exe%3Aclip.png",
            "file:///N:/demo.exe#clip.png",
            "file:///N:/demo.exe?preview=.png",
            "file:///N:/demo.png.cmd",
            "file:///N:/demo.svg",
            "file:///N:/demo.md",
            "javascript:alert(1)",
            "file:///tmp/x",
            "data:text/plain,x",
            "ftp://example.com",
            "//example.com",
            "/root.md",
            "C:\\x.md",
            "http://",
            "https://",
            "mailto:",
            "http://?q",
            "https://[bad",
        ] {
            assert!(matches!(classify(bad), LinkAction::Unsupported), "{bad}");
        }
    }

    #[test]
    fn fragments_decode_percent_encoding() {
        assert_eq!(percent_decode("my%20heading"), "my heading");
        assert_eq!(percent_decode("caf%C3%A9"), "café");
        assert_eq!(percent_decode("bad%2"), "bad%2");
        assert_eq!(percent_decode("100%"), "100%");
    }
}
