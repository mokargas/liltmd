//! Rendered Markdown preview: a read-only, theme-aware document view built on
//! the shared rich-text engine. Blocks are measured and cached so long
//! documents only render what is near the viewport, and the topmost visible
//! block drives synchronized scrolling.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, FontId, Pos2, Sense, Stroke, StrokeKind, Ui, Vec2};
use liltmd_core::markdown::{Block, BlockKind};

use crate::doc::{OpenDoc, ParseService};
use crate::fonts;
use crate::rich::{self, RenderCtx, RenderMode, SearchHighlights};
use crate::sync::{SyncState, ViewKind};
use crate::theme::{Theme, TypographySettings};

/// Render the preview pane and return any Markdown link for the app to open.
pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    sync: &mut SyncState,
    _parse_service: &ParseService,
    search: &SearchHighlights<'_>,
) -> Option<(String, Option<String>)> {
    let p = &theme.palette;
    let pane_rect = ui.max_rect();
    ui.painter().rect_filled(pane_rect, 0.0, p.bg_editor);

    let rev = doc.parsed_rev;
    // Clear measured heights when the parsed structure changes.
    // Height cache invalidation: parsed model, typography, font and column
    // width. (Cleared before the column width is known below; see measured_key.)

    let parsed = doc.parsed.clone();
    let pane_width = ui.available_width();
    let col_width = (pane_width - 88.0).clamp(260.0, typography.reading_width);
    let layout_key = rich::layout_key(doc.parsed_rev, typography, col_width);
    if doc.preview.measured_key != layout_key || doc.preview.measured_rev != doc.parsed_rev {
        doc.preview.height_cache.clear();
        doc.preview.measured_rev = doc.parsed_rev;
        doc.preview.measured_key = layout_key;
    }
    let left_margin = ((pane_width - col_width) * 0.5).max(24.0);
    let top_pad = 26.0f32;

    // Programmatic scroll target from the previous frame's layout, including
    // progress inside a tall block.
    let target = sync.pending_target(ViewKind::Preview);
    let target_offset = target.and_then(|target| {
        crate::sync::resolve_block_target(&doc.preview.positions, target, crate::sync::SCROLL_PROBE)
    });

    let scroll_top = doc.preview.last_offset.y;
    let layout_top = target_offset.unwrap_or(scroll_top);
    let viewport_h = doc
        .preview
        .viewport
        .map(|v| v.height())
        .unwrap_or(ui.available_height());
    let overscan = 700.0f32;

    let scroll_id = egui::Id::new(("preview-scroll", doc.doc.id));
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    if let Some(y) = target_offset {
        scroll = scroll.vertical_scroll_offset(y);
    }

    let text = std::sync::Arc::clone(&doc.parsed_text);
    let mut height_cache = std::mem::take(&mut doc.preview.height_cache);
    let mut code_cache = std::mem::take(&mut doc.visual.view.code_cache);
    crate::rich::trim_code_cache(&mut code_cache, parsed.blocks.len());
    let mut positions: Vec<(usize, f32, f32)> = Vec::with_capacity(parsed.blocks.len());
    let mut open_links = Vec::new();
    let marks = active_marks(search, doc.doc.id, rev);
    let mut pending_edit = doc
        .visual
        .view
        .code_edit
        .as_mut()
        .filter(|edit| edit.base_rev != rev && !edit.is_math);

    sync.selection.begin_preview(ui);
    let output = scroll.show(ui, |ui| {
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_editor);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(left_margin);
            ui.vertical(|ui| {
                ui.set_width(col_width);
                let origin = ui.cursor().top();
                ui.add_space(top_pad);
                for (i, block) in parsed.blocks.iter().enumerate() {
                    let prev = if i > 0 {
                        parsed.blocks.get(i - 1)
                    } else {
                        None
                    };
                    let gap = if i == 0 {
                        0.0
                    } else {
                        rich::block_gap(typography, prev.unwrap(), Some(block))
                    };
                    if gap > 0.0 {
                        ui.add_space(gap);
                    }
                    let start = ui.cursor().top();
                    let top = start - origin;
                    let est = height_cache
                        .get(&block.range.start)
                        .copied()
                        .unwrap_or_else(|| estimate_block(ui, &text, block, typography, col_width));
                    let visible = top + est >= layout_top - overscan
                        && top <= layout_top + viewport_h + overscan;
                    if visible {
                        // The live buffer and the older parsed block share a byte offset,
                        // but must not evict each other's highlighting on every frame.
                        let cache = match &mut pending_edit {
                            Some(edit) if edit.top_block == i => &mut edit.pending_preview,
                            _ => &mut code_cache,
                        };
                        render_preview_block(
                            ui,
                            theme,
                            typography,
                            &text,
                            block,
                            col_width,
                            cache,
                            doc.doc.path.as_deref(),
                            marks,
                            &mut sync.selection,
                            &mut open_links,
                        );
                        // Include widget spacing so replacing a block with its
                        // cached height doesn't move the following heading.
                        let h = (ui.cursor().top() - start).max(1.0);
                        height_cache.insert(block.range.start, h);
                        positions.push((block.range.start, top, h));
                    } else {
                        ui.add_space(est);
                        positions.push((block.range.start, top, est));
                        // Remember the estimate so off-screen blocks (notably
                        // measured math) are not re-estimated every frame.
                        height_cache.insert(block.range.start, est);
                    }
                }
                ui.add_space(90.0);
            });
        });
    });

    sync.selection.end_preview(ui);
    let mut open_document = None;
    for dest in open_links {
        match rich::links::classify(&dest) {
            rich::links::LinkAction::External(url) => {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
            rich::links::LinkAction::Fragment(fragment) => {
                sync.pending_fragment = Some(fragment);
            }
            rich::links::LinkAction::RelativeMarkdown { path, fragment } => {
                open_document = Some((path, fragment));
            }
            rich::links::LinkAction::Unsupported => {}
        }
    }
    doc.preview.height_cache = height_cache;
    doc.visual.view.code_cache = code_cache;
    let offset = output.state.offset();
    let viewport = output.inner_rect;
    doc.preview.last_offset = offset;
    doc.preview.viewport = Some(viewport);
    doc.preview.content_height = output.content_size.y;
    doc.preview.last_layout_width = col_width;
    doc.preview.last_rev = rev;
    doc.preview.positions = positions;

    // Report the topmost visible block and intra-block progress to sync.
    let top_anchor = crate::sync::anchor_for_scroll_offset(
        &doc.preview.positions,
        offset.y,
        crate::sync::SCROLL_PROBE,
    );
    let delta = (offset.y - scroll_top).abs();
    if let Some(target) = target {
        // Measuring previously off-screen blocks can shift an exact jump.
        // Keep the request until the measured offset agrees with the estimate.
        let measured = crate::sync::resolve_block_target(
            &doc.preview.positions,
            target,
            crate::sync::SCROLL_PROBE,
        );
        if measured.is_some_and(|y| target_offset.is_none_or(|old| (old - y).abs() > 0.75)) {
            ui.ctx().request_repaint();
        } else if target_offset.is_some() {
            sync.take_pending_target(ViewKind::Preview);
            if let Some(anchor) = top_anchor {
                sync.arm_following(ViewKind::Preview, anchor);
            }
        }
    } else if delta > 0.75 && !doc.preview.positions.is_empty() {
        if let Some(anchor) = top_anchor {
            sync.report_anchor(ViewKind::Preview, anchor);
        }
    }
    doc.preview.top_byte = top_anchor.map(|anchor| anchor.byte).unwrap_or(0);
    if doc.parsed_is_current() {
        if let Some(fragment) = sync.pending_fragment.take() {
            if let Some(byte) = resolve_heading_fragment(&parsed, &fragment) {
                sync.navigate_to(byte);
                ui.ctx().request_repaint();
            }
        }
    }
    open_document
}

fn active_marks<'a, 'b>(
    search: &'a SearchHighlights<'b>,
    doc_id: u64,
    revision: u64,
) -> Option<&'a SearchHighlights<'b>> {
    (search.is_current(doc_id, revision) && !search.is_empty()).then_some(search)
}

fn resolve_heading_fragment(
    parsed: &liltmd_core::markdown::ParsedDoc,
    fragment: &str,
) -> Option<usize> {
    if fragment.is_empty() {
        return Some(0);
    }
    parsed
        .outline
        .iter()
        .find(|heading| heading.anchor == fragment || heading.anchor.eq_ignore_ascii_case(fragment))
        .map(|heading| heading.content.start)
}

#[allow(clippy::too_many_arguments)]
fn render_preview_block(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    text: &str,
    block: &Block,
    col_width: f32,
    code_cache: &mut crate::rich::CodeCache,
    doc_path: Option<&Path>,
    marks: Option<&SearchHighlights<'_>>,
    selection: &mut crate::selection::SelectionSync,
    open_links: &mut Vec<String>,
) {
    // Standalone images get a real image widget instead of a text chip.
    if let BlockKind::Paragraph { content } = &block.kind {
        if let Some(img) = parse_standalone_image(text, content) {
            return render_image_block(ui, theme, typography, &img, col_width, doc_path);
        }
    }
    let mut ctx = RenderCtx {
        theme,
        typo: typography,
        mode: RenderMode::Preview,
        selection,
        column_width: col_width,
        code_cache,
        quote: false,
        show_markers: false,
    };
    let out = rich::render_block_with_marks(ui, &mut ctx, text, block, marks);
    open_links.extend(out.open_links);
    // Subtle rule under level-1 and level-2 headings for hierarchy.
    if let BlockKind::Heading { level, .. } = &block.kind {
        if *level <= 2 {
            let rect = out.rect;
            let y = rect.bottom() + 3.0;
            ui.painter().line_segment(
                [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
                Stroke::new(1.0, theme.palette.border_subtle),
            );
            ui.add_space(5.0);
        }
    }
}

struct ImageRef {
    alt: String,
    url: String,
}

fn parse_standalone_image(text: &str, content: &std::ops::Range<usize>) -> Option<ImageRef> {
    let raw = text.get(content.clone())?.trim();
    if !raw.starts_with("![") || !raw.ends_with(')') {
        return None;
    }
    let close = raw.find("](")?;
    let alt = raw[2..close].to_string();
    let mut url = raw[close + 2..raw.len() - 1].trim().to_string();
    // Strip an optional title: `url "title"`.
    if let Some(idx) = url.find(char::is_whitespace) {
        let rest = url[idx..].trim();
        if rest.starts_with('"') || rest.starts_with('\'') {
            url.truncate(idx);
        }
    }
    Some(ImageRef { alt, url })
}

fn resolve_image_path(doc_path: Option<&Path>, url: &str) -> Option<PathBuf> {
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("data:") {
        return None;
    }
    let decoded = url.replace("%20", " ");
    let p = PathBuf::from(&decoded);
    if p.is_absolute() {
        return Some(p);
    }
    let base = doc_path
        .and_then(|d| d.parent())
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    Some(base.join(p))
}

fn file_uri(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if s.starts_with('/') {
        format!("file://{s}")
    } else {
        format!("file:///{s}")
    }
}

fn render_image_block(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    img: &ImageRef,
    col_width: f32,
    doc_path: Option<&Path>,
) {
    let p = &theme.palette;
    let caption = |ui: &mut Ui, text: &str, color: egui::Color32| {
        let galley = ui.painter().layout(
            text.to_string(),
            FontId::new(
                typography.doc_font_size * 0.8,
                typography.body_italic_family(),
            ),
            color,
            col_width,
        );
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(col_width, galley.size().y + 4.0), Sense::hover());
        ui.painter().galley(
            Pos2::new(rect.center().x - galley.size().x / 2.0, rect.top() + 2.0),
            galley,
            color,
        );
    };
    let resolved = resolve_image_path(doc_path, &img.url);
    let exists = resolved.as_ref().map(|pp| pp.exists()).unwrap_or(false);
    if let (Some(path), true) = (resolved, exists) {
        let uri = file_uri(&path);
        let max_w = col_width.min(typography.reading_width);
        let image = egui::Image::new(uri)
            .max_width(max_w)
            .alt_text(img.alt.clone());
        ui.vertical_centered(|ui| {
            ui.add(image);
        });
        if !img.alt.is_empty() {
            caption(ui, &img.alt, p.text_tertiary);
        }
        return;
    }
    // Fallback card for missing or remote images.
    let card_h = 54.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(col_width, card_h), Sense::hover());
    ui.painter().rect_filled(rect, theme.radius(6), p.bg_subtle);
    ui.painter().rect_stroke(
        rect.shrink(0.5),
        theme.radius(6),
        Stroke::new(1.0, p.border_subtle),
        StrokeKind::Inside,
    );
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        egui_phosphor::regular::IMAGE,
        crate::widgets::phosphor(18.0),
        p.accent_text,
    );
    let label = if img.alt.is_empty() {
        img.url.clone()
    } else {
        format!("{} · {}", img.alt, img.url)
    };
    ui.painter().text(
        Pos2::new(rect.left() + 42.0, rect.center().y),
        Align2::LEFT_CENTER,
        crate::widgets::truncate(&label, 90),
        FontId::new(typography.doc_font_size * 0.8, fonts::ui()),
        p.text_secondary,
    );
}

/// Height estimate used for off-screen blocks; math is measured with the
/// renderer's own box model so scroll targets and virtualization match paint.
fn estimate_block(
    ui: &Ui,
    text: &str,
    block: &Block,
    typography: &TypographySettings,
    col_width: f32,
) -> f32 {
    if let BlockKind::MathBlock { content, .. } = &block.kind {
        let src = text.get(content.clone()).unwrap_or("");
        return rich::estimate_math_height(ui, src, typography);
    }
    rich::estimate_block_height(text, block, typography, col_width)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{
        pos2, vec2, Event, FullOutput, Modifiers, OutputCommand, PointerButton, Pos2, Rect,
    };

    #[test]
    fn stale_search_state_is_not_painted() {
        let range = 0..4;
        let current = SearchHighlights::new(std::slice::from_ref(&range), 0, Some(3), 9);
        assert!(active_marks(&current, 3, 9).is_some());
        assert!(active_marks(&current, 3, 10).is_none());
        assert!(active_marks(&current, 4, 9).is_none());
        let empty = SearchHighlights::new(&[], 0, Some(3), 9);
        assert!(active_marks(&empty, 3, 9).is_none());
    }

    struct Harness {
        ctx: egui::Context,
        theme: Theme,
        typo: TypographySettings,
        doc: OpenDoc,
        sync: SyncState,
        service: ParseService,
        time: f64,
    }

    impl Harness {
        fn new(markdown: &str) -> Self {
            let ctx = egui::Context::default();
            fonts::install(&ctx);
            let service = ParseService::start();
            Self {
                ctx,
                theme: Theme::new(crate::theme::ResolvedTheme::Light),
                typo: TypographySettings::default(),
                doc: OpenDoc::new_untitled(markdown),
                sync: SyncState::default(),
                service,
                time: 0.0,
            }
        }

        fn frame(&mut self, events: Vec<Event>) -> FullOutput {
            let matches: Vec<std::ops::Range<usize>> = Vec::new();
            let search = SearchHighlights::new(&matches, 0, None, self.doc.parsed_rev);
            self.time += 1.0 / 60.0;
            let mut output = self.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700.0, 600.0))),
                    time: Some(self.time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    ui.set_width(700.0);
                    show(
                        ui,
                        &self.theme,
                        &self.typo,
                        &mut self.doc,
                        &mut self.sync,
                        &self.service,
                        &search,
                    );
                },
            );
            output.textures_delta.clear();
            output
        }

        fn settle(&mut self) -> FullOutput {
            self.frame(vec![]);
            self.frame(vec![])
        }

        fn pointer(&mut self, pos: Pos2) -> FullOutput {
            self.frame(vec![Event::PointerMoved(pos)])
        }

        fn click_with_modifiers(&mut self, pos: Pos2, modifiers: Modifiers) -> Vec<FullOutput> {
            let moved = self.pointer(pos);
            let mut press = vec![Event::PointerMoved(pos)];
            if modifiers != Modifiers::NONE {
                press.push(Event::ModifiersChanged(modifiers));
            }
            press.push(Self::button(pos, true, modifiers));
            let pressed = self.frame(press);
            let mut release = vec![Self::button(pos, false, modifiers)];
            if modifiers != Modifiers::NONE {
                release.push(Event::ModifiersChanged(Modifiers::NONE));
            }
            let released = self.frame(release);
            vec![moved, pressed, released]
        }

        fn button(pos: Pos2, pressed: bool, modifiers: Modifiers) -> Event {
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers,
            }
        }
    }

    fn shape_for<'a>(output: &'a FullOutput, needle: &str) -> &'a egui::epaint::TextShape {
        crate::app::painted_text(output)
            .find(|t| t.galley.text().contains(needle))
            .unwrap_or_else(|| panic!("no painted text containing {needle:?}"))
    }

    fn glyph_center(shape: &egui::epaint::TextShape, needle: &str) -> Pos2 {
        let text = shape.galley.text();
        let byte = text
            .find(needle)
            .unwrap_or_else(|| panic!("{needle:?} not in {text:?}"));
        let target = text[..byte].chars().count();
        let mut start = 0usize;
        for row in &shape.galley.rows {
            let count = row.glyphs.len();
            if (start..start + count).contains(&target) {
                let glyph = &row.glyphs[target - start];
                return glyph
                    .logical_rect()
                    .translate(row.pos.to_vec2())
                    .translate(shape.pos.to_vec2())
                    .center();
            }
            start += count + usize::from(row.ends_with_newline);
        }
        panic!("glyph {needle:?} not found in {text:?}");
    }

    fn open_urls(outputs: &[FullOutput]) -> Vec<String> {
        outputs
            .iter()
            .flat_map(|out| out.platform_output.commands.iter())
            .filter_map(|cmd| match cmd {
                OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn preview_click_opens_http_https_and_mailto_links() {
        for dest in [
            "https://example.com/docs",
            "http://example.com/a?b=1#c",
            "mailto:hello@example.com",
            "HTTPS://Example.com/Upper",
        ] {
            let markdown = format!("Before [docs]({dest}) after\n");
            let mut h = Harness::new(&markdown);
            let first = h.settle();
            let pos = glyph_center(shape_for(&first, "docs"), "docs");
            let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
            assert_eq!(
                open_urls(&outputs),
                vec![dest.to_string()],
                "{dest}: {:?}",
                outputs
                    .iter()
                    .map(|o| &o.platform_output.commands)
                    .collect::<Vec<_>>()
            );
            assert_eq!(h.doc.doc.text(), markdown);
        }
    }

    #[test]
    fn preview_click_opens_local_media_with_code_labels() {
        for dest in [
            "file:///N:/previews/quick%20shot.gif",
            "file:///N:/previews/screenshot.PNG",
            "file:///N:/previews/replay.mp4",
        ] {
            let mut h = Harness::new(&format!("After: [`clip`]({dest})\n"));
            let first = h.settle();
            let pos = glyph_center(shape_for(&first, "clip"), "clip");
            let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
            assert_eq!(open_urls(&outputs), [dest]);
        }
    }

    #[test]
    fn preview_relative_link_opens_and_reuses_tab_at_heading() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = crate::app::screenshot_app(&ctx, dir.path());
        app.apply_preset("Reading");
        let notes = dir.path().join("notes.md");
        let guide = dir.path().join("Media Guide.md");
        let link = "For [release media](./Media%20Guide.md#player-updates) see the guide.";
        std::fs::write(&notes, link).unwrap();
        let filler = "Some notes.\n\n".repeat(40);
        std::fs::write(&guide, format!("{filler}## Player updates\n\n{filler}")).unwrap();
        app.open_path(&notes, false).unwrap();
        let frame = |app: &mut crate::app::LiltMdApp, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(700., 400.))),
                    events,
                    ..Default::default()
                },
                |ui| app.show_central(ui),
            );
            out.textures_delta.clear();
            out
        };
        for _ in 0..2 {
            app.switch_doc(0);
            frame(&mut app, vec![]);
            let first = frame(&mut app, vec![]);
            let pos = glyph_center(shape_for(&first, "release media"), "media");
            frame(&mut app, vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                let out = frame(
                    &mut app,
                    vec![Harness::button(pos, pressed, Modifiers::NONE)],
                );
                assert!(open_urls(&[out]).is_empty());
            }
            assert_eq!(app.active_doc().unwrap().doc.path.as_ref(), Some(&guide));
            assert_eq!(app.docs.len(), 2);
            assert_eq!(app.docs[0].doc.text(), link);
            for _ in 0..3 {
                frame(&mut app, vec![]);
            }
            let out = frame(&mut app, vec![]);
            let heading = shape_for(&out, "Player updates");
            let top = app.active_doc().unwrap().preview.viewport.unwrap().top();
            assert!(
                (top..top + 40.).contains(&heading.pos.y),
                "heading at {:?}",
                heading.pos
            );
        }
    }

    #[test]
    fn preview_click_ignores_unsafe_and_unhandled_link_targets() {
        for dest in [
            "javascript:alert(1)",
            "file:///tmp/secret.md",
            "data:text/html,hello",
            "ftp://example.com/file",
            "//example.com/x",
            "../secret.md",
            "file://server/share/clip.png",
            "file:///N:/preview.gif.exe",
            "C:\\secret.md",
            "http://",
            "https://",
            "mailto:",
        ] {
            let markdown = format!("[docs]({dest}) and [safe](https://safe.test/x) end\n");
            let mut h = Harness::new(&markdown);
            let first = h.settle();
            let pos = glyph_center(shape_for(&first, "docs"), "docs");
            let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
            assert!(
                open_urls(&outputs).is_empty(),
                "{dest}: {:?}",
                open_urls(&outputs)
            );
            // The safe link next to it still works, proving the fixture is live.
            let safe = glyph_center(shape_for(&first, "safe"), "safe");
            let outputs = h.click_with_modifiers(safe, Modifiers::NONE);
            assert_eq!(open_urls(&outputs), vec!["https://safe.test/x".to_string()]);
        }
    }

    #[test]
    fn preview_click_only_on_link_label_glyphs() {
        let markdown = "Before [docs](https://example.com) after\n";
        let mut h = Harness::new(markdown);
        let first = h.settle();
        let shape = shape_for(&first, "docs");
        let after = glyph_center(shape, "after");
        let beyond = pos2(
            shape.pos.x + shape.galley.size().x + 60.0,
            shape.pos.y + 8.0,
        );
        for pos in [after, beyond] {
            let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
            assert!(open_urls(&outputs).is_empty(), "{pos:?}");
        }
    }

    #[test]
    fn preview_wrapped_link_ends_at_its_last_glyph() {
        let markdown = format!("[{}endZ](https://example.org)!", "long label ".repeat(20));
        let mut h = Harness::new(&markdown);
        let output = h.settle();
        let shape = shape_for(&output, "endZ");
        assert!(shape.galley.rows.len() > 1);
        let last = shape.galley.rows.last().unwrap();
        for (ch, expected) in [('Z', vec!["https://example.org"]), ('!', vec![])] {
            let glyph = last.glyphs.iter().find(|g| g.chr == ch).unwrap();
            let pos = shape.pos + last.pos.to_vec2() + glyph.logical_rect().center().to_vec2();
            let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
            assert_eq!(open_urls(&outputs), expected, "clicked {ch}");
        }
    }

    #[test]
    fn preview_link_drag_selects_without_opening() {
        let markdown = "Before [docs](https://example.com) after\n";
        let mut h = Harness::new(markdown);
        let first = h.settle();
        let shape = shape_for(&first, "docs");
        let start = glyph_center(shape, "docs");
        let end = glyph_center(shape, "after");
        let moved = h.pointer(start);
        let pressed = h.frame(vec![
            Event::PointerMoved(start),
            Harness::button(start, true, Modifiers::NONE),
        ]);
        let dragged = h.pointer(end);
        let released = h.frame(vec![Harness::button(end, false, Modifiers::NONE)]);
        let copied = h.frame(vec![Event::Copy]);
        let outputs = [moved, pressed, dragged, released];
        assert!(open_urls(&outputs).is_empty());
        assert_eq!(h.doc.doc.text(), markdown);
        assert!(
            copied
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, OutputCommand::CopyText(text) if !text.is_empty())),
            "{:?}",
            copied.platform_output.commands
        );
    }

    #[test]
    fn preview_shift_click_extends_selection_instead_of_opening_link() {
        for modifiers in [Modifiers::SHIFT, Modifiers::COMMAND] {
            let markdown = "Before [docs](https://example.com) after\n";
            let mut h = Harness::new(markdown);
            let first = h.settle();
            let shape = shape_for(&first, "docs");
            let pos = glyph_center(shape, "s after") + vec2(1., 0.);
            if modifiers.shift {
                let start = glyph_center(shape, "Before") - vec2(1., 0.);
                h.click_with_modifiers(start, Modifiers::NONE);
                h.time += 0.5;
                let outputs = h.click_with_modifiers(pos, modifiers);
                assert!(open_urls(&outputs).is_empty(), "shift-click opened");
                let copied = h.frame(vec![Event::Copy]);
                let commands = &copied.platform_output.commands;
                assert!(
                    commands.iter().any(
                        |cmd| matches!(cmd, OutputCommand::CopyText(text) if text == "Before docs")
                    ),
                    "{commands:?}"
                );
            } else {
                let outputs = h.click_with_modifiers(pos, modifiers);
                assert_eq!(
                    open_urls(&outputs),
                    vec!["https://example.com".to_string()],
                    "non-shift modifiers should not disable the link"
                );
            }
        }
    }

    #[test]
    fn preview_fragment_link_jumps_to_matching_heading_via_sync() {
        let markdown = "[jump](#second-heading)\n\n# First\n\nbody\n\n## Second heading\n\nmore\n";
        let mut h = Harness::new(markdown);
        let expected = h
            .doc
            .parsed
            .outline
            .iter()
            .find(|heading| heading.anchor == "second-heading")
            .unwrap()
            .content
            .start;
        let first = h.settle();
        let pos = glyph_center(shape_for(&first, "jump"), "jump");
        let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
        assert!(open_urls(&outputs).is_empty());
        let target = h
            .sync
            .pending_target(ViewKind::Source)
            .expect("fragment click queues synchronized navigation");
        assert_eq!(target.anchor.byte, expected);
        assert!(target.anchor.byte > 0);
        assert!(h.sync.pending_target(ViewKind::Preview).is_some());
    }

    #[test]
    fn preview_unknown_fragment_does_not_open_or_scroll() {
        let markdown = "[jump](#missing)\n\n# First\n\nbody\n";
        let mut h = Harness::new(markdown);
        let first = h.settle();
        let pos = glyph_center(shape_for(&first, "jump"), "jump");
        let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
        assert!(open_urls(&outputs).is_empty());
        assert!(h.sync.pending_target(ViewKind::Source).is_none());
    }

    #[test]
    fn preview_link_hover_shows_pointer_and_destination_only_on_label() {
        let markdown = "Before [docs](https://ex.test/docs) after\n";
        let mut h = Harness::new(markdown);
        h.ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let first = h.settle();
        let shape = shape_for(&first, "docs");
        let link = glyph_center(shape, "docs");
        let after = glyph_center(shape, "after");
        h.pointer(link);
        let hovered = h.frame(vec![]);
        assert_eq!(
            hovered.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        let texts: Vec<String> = crate::app::painted_text(&hovered)
            .map(|t| t.galley.text().to_string())
            .collect();
        assert!(
            texts.iter().any(|t| t == "https://ex.test/docs"),
            "destination tooltip missing: {texts:?}"
        );

        h.pointer(after);
        let away = h.frame(vec![]);
        assert_ne!(
            away.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        let texts: Vec<String> = crate::app::painted_text(&away)
            .map(|t| t.galley.text().to_string())
            .collect();
        assert!(
            !texts.iter().any(|t| t == "https://ex.test/docs"),
            "tooltip remained off the label: {texts:?}"
        );
    }

    #[test]
    fn preview_unsafe_link_hover_is_not_interactive() {
        let markdown = "[docs](javascript:alert(1)) after\n";
        let mut h = Harness::new(markdown);
        h.ctx.memory_mut(|m| m.set_everything_is_visible(true));
        let first = h.settle();
        let label = shape_for(&first, "docs");
        assert!(label
            .galley
            .job
            .sections
            .iter()
            .all(|s| s.format.underline.is_empty()));
        let pos = glyph_center(shape_for(&first, "docs"), "docs");
        h.pointer(pos);
        let hovered = h.frame(vec![]);
        assert_ne!(
            hovered.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
        let texts: Vec<String> = crate::app::painted_text(&hovered)
            .map(|t| t.galley.text().to_string())
            .collect();
        assert!(
            !texts.iter().any(|t| t.contains("javascript:")),
            "unsafe destination tooltip: {texts:?}"
        );
    }

    #[test]
    fn preview_table_link_click_opens() {
        let markdown =
            "| Name | Link |\n| --- | --- |\n| row | [table link](https://ex.test/table) |\n";
        let mut h = Harness::new(markdown);
        let first = h.settle();
        let pos = glyph_center(shape_for(&first, "table link"), "table link");
        let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
        assert_eq!(
            open_urls(&outputs),
            vec!["https://ex.test/table".to_string()]
        );
    }

    #[test]
    fn preview_links_work_in_nested_blocks_and_formatted_labels() {
        for (markdown, label, dest) in [
            ("# [docs](https://ex.test/h)\n", "docs", "https://ex.test/h"),
            ("- [docs](https://ex.test/l)\n", "docs", "https://ex.test/l"),
            (
                "1. [docs](https://ex.test/o)\n",
                "docs",
                "https://ex.test/o",
            ),
            ("> [docs](https://ex.test/q)\n", "docs", "https://ex.test/q"),
            (
                "Before [café **bold**](https://ex.test/u) after\n",
                "café",
                "https://ex.test/u",
            ),
            (
                "Before [café **bold**](https://ex.test/u) after\n",
                "bold",
                "https://ex.test/u",
            ),
        ] {
            let mut h = Harness::new(markdown);
            let first = h.settle();
            let pos = glyph_center(shape_for(&first, label), label);
            let outputs = h.click_with_modifiers(pos, Modifiers::NONE);
            assert_eq!(
                open_urls(&outputs),
                vec![dest.to_string()],
                "{markdown:?} / {label:?}"
            );
        }
    }

    #[test]
    fn preview_link_markup_markers_are_not_clickable() {
        let markdown = "Before [**bold**](https://ex.test/x) after\n";
        let mut h = Harness::new(markdown);
        let first = h.settle();
        let shape = shape_for(&first, "Before bold after");
        // The hidden `**` markers occupy no layout space; the gap between
        // "Before" and "bold" belongs to the plain text space, not the link.
        let before = glyph_center(shape, "Before");
        let outputs = h.click_with_modifiers(before, Modifiers::NONE);
        assert!(open_urls(&outputs).is_empty());
        let bold = glyph_center(shape, "bold");
        let outputs = h.click_with_modifiers(bold, Modifiers::NONE);
        assert_eq!(open_urls(&outputs), vec!["https://ex.test/x".to_string()]);
    }
}
