use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, text::CCursor, text::LayoutJob, Align2, CursorIcon, FontId, Id, Pos2, Rect, Sense,
    Stroke, TextFormat, Ui, Vec2,
};
use liltmd_core::edit as edit_ops;
use liltmd_core::highlight::CodeHighlighter;
use liltmd_core::markdown::{Block, BlockKind, ParsedDoc};

use crate::doc::{OpenDoc, ParseService};
use crate::fonts;
use crate::rich::{self, BlockOutput, LeafEditor};
use crate::theme::{Theme, TypographySettings};

use super::edit_state::{
    apply_tx, byte_to_char, char_to_byte, find_editable_leaf, find_leaf_in_block_by_start,
    hard_break_for_text, inline_edit_at_offset, leaf_action, leaf_editable_content,
    mapped_click_byte, start_code_edit, start_inline_edit, try_rebind_inline_edit,
    tx_for_buffer_diff, CodeEdit, InlineEdit, LeafAction, VisualViewState,
};

/// Apply a structural Enter transaction and open the inline editor on the
/// resulting block (or on the synthetic empty paragraph slot).
pub(super) fn apply_structural_enter(
    doc: &mut OpenDoc,
    parse: &ParseService,
    top_block: usize,
    content: &Range<usize>,
    split: usize,
    selection: Option<Range<usize>>,
) -> Option<InlineEdit> {
    let text = doc.doc.text();
    let result = edit_ops::structural_enter_selected(
        &text,
        &doc.parsed,
        top_block,
        content,
        split,
        selection,
    )?;
    if !apply_tx(doc, parse, result.tx) {
        return None;
    }
    inline_edit_at_offset(doc, result.caret, true)
}

pub(super) fn take_inline_enter_key(ctx: &egui::Context) -> Option<bool> {
    let mut result = None;
    ctx.input_mut(|input| {
        let mut kept = Vec::with_capacity(input.events.len());
        for event in input.events.drain(..) {
            match event {
                egui::Event::Key {
                    key: egui::Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.ctrl
                    && !modifiers.command
                    && !modifiers.alt
                    && !modifiers.mac_cmd =>
                {
                    result = Some(modifiers.shift);
                }
                other => kept.push(other),
            }
        }
        input.events = kept;
    });
    result
}

// ---------------------------------------------------------------------------
// Inline editor hook
// ---------------------------------------------------------------------------

pub(super) struct InlineEditorHook<'a> {
    pub(super) edit: &'a mut InlineEdit,
    pub(super) theme: &'a Theme,
    pub(super) typo: &'a TypographySettings,
    pub(super) show_markers: bool,
}

impl LeafEditor for InlineEditorHook<'_> {
    fn content_start(&self) -> usize {
        self.edit.content.start
    }

    fn render(&mut self, ui: &mut Ui, block: &Block, content: &Range<usize>, width: f32) -> f32 {
        let theme = self.theme;
        let typo = self.typo;
        let p = &theme.palette;
        let base = match &block.kind {
            BlockKind::Heading { level, .. } => rich::InlineBase::heading(theme, typo, *level),
            _ => rich::InlineBase::body(theme, typo, false),
        };
        let edit_id = Id::new(("liltmd-visual-inline", content.start));
        let ctx = ui.ctx().clone();
        // Apply requested caret / selection before the widget runs. The flags
        // stay pending until the editor actually has focus (egui ignores cursor
        // state on an unfocused TextEdit).
        let has_pending_cursor = self.edit.select_all
            || self.edit.restore_selection.is_some()
            || self.edit.pending_cursor.is_some();
        if has_pending_cursor {
            let mut st = egui::TextEdit::load_state(&ctx, edit_id).unwrap_or_default();
            let total_chars = self.edit.buffer.chars().count();
            if self.edit.select_all {
                st.cursor
                    .set_char_range(Some(egui::text_selection::CCursorRange::two(
                        CCursor::new(0),
                        CCursor::new(total_chars),
                    )));
            } else if let Some((s, e)) = self.edit.restore_selection {
                let s = s.min(total_chars);
                let e = e.min(total_chars);
                st.cursor
                    .set_char_range(Some(egui::text_selection::CCursorRange::two(
                        CCursor::new(s),
                        CCursor::new(e),
                    )));
            } else if let Some(c) = self.edit.pending_cursor {
                let c = c.min(total_chars);
                st.cursor
                    .set_char_range(Some(egui::text_selection::CCursorRange::one(CCursor::new(
                        c,
                    ))));
            }
            st.store(&ctx, edit_id);
        }

        let show_markers = self.show_markers;
        let mut layouter =
            |ui: &Ui, buf: &dyn egui::TextBuffer, wrap_width: f32| -> Arc<egui::Galley> {
                let text = buf.as_str();
                let job = rich::inline_job(
                    text,
                    &(0..text.len()),
                    theme,
                    typo,
                    &base,
                    wrap_width,
                    !show_markers,
                );
                ui.fonts_mut(|f| f.layout_job(job))
            };

        // A subtle editing surface: faint accent left rule is painted after.
        let start = ui.cursor().min;
        let out = egui::TextEdit::multiline(&mut self.edit.buffer)
            .id(edit_id)
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::symmetric(0, 2))
            .desired_width(width)
            .desired_rows(1)
            .lock_focus(true)
            .layouter(&mut layouter)
            .show(ui);
        let response = &out.response;
        if self.edit.focus_requested {
            response.request_focus();
            if response.has_focus() {
                self.edit.focus_requested = false;
            }
        }
        if has_pending_cursor && response.has_focus() {
            self.edit.select_all = false;
            self.edit.restore_selection = None;
            self.edit.pending_cursor = None;
        }
        let galley = out.galley.clone();
        let galley_pos = out.galley_pos;
        let height = (galley.size().y + 4.0).max(typo.doc_font_size * base.line_height);
        let rect = Rect::from_min_size(start, Vec2::new(width, height));
        self.edit.editor_rect = Some(rect.expand2(Vec2::new(6.0, 4.0)));

        // Caret position, selection and slash trigger.
        let mut caret_char = self.edit.buffer.chars().count();
        let mut sel = None;
        if let Some(range) = &out.cursor_range {
            let a = range.primary.index.0.min(self.edit.buffer.chars().count());
            let b = range
                .secondary
                .index
                .0
                .min(self.edit.buffer.chars().count());
            caret_char = a;
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            if lo != hi {
                sel = Some((lo, hi));
                let ra = galley.pos_from_cursor(CCursor::new(lo));
                let rb = galley.pos_from_cursor(CCursor::new(hi));
                self.edit.selection_rect = Some(Rect::from_min_max(
                    galley_pos + ra.min.to_vec2(),
                    galley_pos + rb.max.to_vec2(),
                ));
            } else {
                self.edit.selection_rect = None;
            }
            let r = galley.pos_from_cursor(CCursor::new(a));
            self.edit.caret_pos = Some(Pos2::new(
                galley_pos.x + r.left(),
                galley_pos.y + r.bottom(),
            ));
        }
        self.edit.selection_chars = sel;
        self.edit.restore_selection = None;
        self.edit.last_caret = caret_char;

        // Slash trigger: the line at the caret starts with "/". This covers
        // both typing "/" alone and pasting a full "/heading 2" query.
        let caret_byte = char_to_byte(&self.edit.buffer, caret_char);
        let line_start = self.edit.buffer[..caret_byte]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        if self.edit.buffer.is_char_boundary(line_start)
            && self.edit.buffer[line_start..caret_byte].starts_with('/')
            && !self.edit.buffer[line_start..caret_byte].contains('\n')
        {
            self.edit.slash_request = Some(line_start);
        }

        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.edit.close = true;
        }
        // A thin accent rule marks the block being edited.
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(start.x - 12.0, start.y + 3.0),
                Vec2::new(2.5, (height - 6.0).max(8.0)),
            ),
            1.5,
            p.accent,
        );
        height
    }
}

pub(super) fn format_inline_in_edit(edit: &mut InlineEdit, marker: &str) -> bool {
    let Some((lo, hi)) = edit.selection_chars else {
        return false;
    };
    let b_lo = char_to_byte(&edit.buffer, lo);
    let b_hi = char_to_byte(&edit.buffer, hi);
    if let Some((s, e, new_text)) =
        liltmd_core::inline::toggle_inline_marker(&edit.buffer, &(b_lo..b_hi), marker)
    {
        edit.buffer.replace_range(s..e, &new_text);
        let inserted = edit.buffer[..s].chars().count();
        let end = inserted + new_text.chars().count();
        let m = marker.chars().count();
        let sel = if new_text.starts_with(marker)
            && new_text.ends_with(marker)
            && new_text.len() >= 2 * marker.len()
        {
            (inserted + m, end.saturating_sub(m))
        } else {
            (inserted, end)
        };
        edit.restore_selection = Some(sel);
        edit.focus_requested = true;
        return true;
    }
    false
}

pub(super) fn format_link_inline(edit: &mut InlineEdit) -> bool {
    let Some((lo, hi)) = edit.selection_chars else {
        return false;
    };
    let b_lo = char_to_byte(&edit.buffer, lo);
    let b_hi = char_to_byte(&edit.buffer, hi);
    let label = edit.buffer[b_lo..b_hi].to_string();
    let replacement = format!("[{label}](https://)");
    edit.buffer.replace_range(b_lo..b_hi, &replacement);
    let start_char = edit.buffer[..b_lo].chars().count();
    let url_start = start_char + 1 + label.chars().count() + 2;
    edit.restore_selection = Some((url_start, url_start + "https://".len()));
    edit.focus_requested = true;
    true
}

#[cfg(test)]
thread_local! {
    pub(super) static LAYOUT_BYTES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn layout_code_job(ui: &Ui, job: LayoutJob) -> Arc<egui::Galley> {
    #[cfg(test)]
    LAYOUT_BYTES.set(LAYOUT_BYTES.get() + job.text.len());
    ui.fonts_mut(|f| f.layout_job(job))
}

#[derive(Clone)]
struct CodeBatch {
    before: Option<Arc<CodeHighlighter>>,
    after: Option<Arc<CodeHighlighter>>,
    galley: Arc<egui::Galley>,
}

#[derive(Clone)]
pub(super) struct CodeLayout {
    probe: Arc<egui::Galley>,
    width: f32,
    syntax: crate::theme::SyntaxPalette,
    lang: String,
    batches: Vec<CodeBatch>,
}

impl CodeLayout {
    fn layout(&mut self, ui: &Ui, text: &str, format: TextFormat) -> Arc<egui::Galley> {
        const LINES: usize = 8;
        let mut state = Some(Arc::new(CodeHighlighter::new(&self.lang)));
        let mut galleys = Vec::with_capacity(self.batches.len());
        let mut start = 0;
        let mut y = ui.cursor().min.y;
        // concat restores one LF between galleys. Leave CRs and empty rows in place.
        let ends = text
            .match_indices('\n')
            .map(|(i, _)| i)
            .skip(LINES - 1)
            .step_by(LINES)
            .chain(std::iter::once(text.len()));
        for (i, end) in ends.enumerate() {
            let part = &text[start..end];
            start = end + 1;
            // Keep previously highlighted rows when scrolling back up.
            let cached = self.batches.get(i);
            if y > ui.clip_rect().bottom()
                && !cached.is_some_and(|b| {
                    b.before.is_some() && b.before == state && b.galley.text() == part
                })
            {
                state = None;
            }
            // A multiline token can change the colour of otherwise identical text.
            if !cached.is_some_and(|b| b.galley.text() == part && b.before == state) {
                let mut job = LayoutJob::default();
                job.wrap.max_width = self.width;
                let mut after = state.as_deref().cloned();
                if let Some(h) = &mut after {
                    for (line_no, line) in part.split('\n').enumerate() {
                        if line_no > 0 {
                            job.append("\n", 0., format.clone());
                        }
                        for span in h.line(line) {
                            job.append(
                                &span.text,
                                0.,
                                TextFormat {
                                    color: self.syntax.color(span.kind),
                                    ..format.clone()
                                },
                            );
                        }
                        if line.ends_with('\r') {
                            job.append("\r", 0., format.clone());
                        }
                    }
                }
                if job.text.is_empty() {
                    job.append(part, 0., format.clone());
                }
                debug_assert_eq!(job.text, part);
                let batch = CodeBatch {
                    before: state,
                    after: after.map(Arc::new),
                    galley: layout_code_job(ui, job),
                };
                if i == self.batches.len() {
                    self.batches.push(batch);
                } else {
                    self.batches[i] = batch;
                }
            }
            let batch = &self.batches[i];
            state = batch.after.clone();
            y += batch.galley.size().y;
            galleys.push(batch.galley.clone());
        }
        self.batches.truncate(galleys.len());
        // TextEdit needs one literal buffer for cursor navigation and selection.
        // The child row meshes already carry the syntax colours.
        let mut job = LayoutJob::default();
        job.wrap.max_width = self.width;
        job.append(text, 0., format);
        Arc::new(egui::Galley::concat(
            Arc::new(job),
            &galleys,
            ui.pixels_per_point(),
        ))
    }
}

pub(super) fn render_code_editor(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    edit: &mut CodeEdit,
    width: f32,
    cache: &mut rich::CodeCache,
) -> (f32, Rect, Option<std::ops::Range<usize>>) {
    let p = &theme.palette;
    let mono_size = (typography.doc_font_size * 0.86).clamp(11.5, 16.0);
    let lang = match &edit.block.kind {
        BlockKind::CodeBlock(cb) => cb.info.clone(),
        _ => String::new(),
    };
    let _start = ui.cursor().min;
    let header_h = 26.0;
    let edit_id = Id::new(("liltmd-code-edit", edit.content.start));
    let ctx = ui.ctx().clone();
    if edit.focus_requested {
        let cursor = edit
            .pending_cursor
            .take()
            .unwrap_or_else(|| edit.buffer.chars().count());
        let mut st = egui::TextEdit::load_state(&ctx, edit_id).unwrap_or_default();
        st.cursor
            .set_char_range(Some(egui::text_selection::CCursorRange::one(CCursor::new(
                cursor,
            ))));
        st.store(&ctx, edit_id);
        ui.memory_mut(|m| m.request_focus(edit_id));
        edit.focus_requested = false;
    }
    let is_math = edit.is_math;
    let mut layouter = |ui: &Ui,
                        buf: &dyn egui::TextBuffer,
                        wrap_width: f32|
     -> Arc<egui::Galley> {
        let text = buf.as_str();
        let mut job = LayoutJob::default();
        job.wrap.max_width = wrap_width;
        let format = |color| TextFormat {
            font_id: FontId::new(mono_size, fonts::mono()),
            color,
            line_height: Some(mono_size * 1.58),
            ..Default::default()
        };
        if !is_math && text.match_indices('\n').nth(63).is_some() {
            let plain = format(p.text_primary);
            // As in rich::render_code_card, a font-cache miss invalidates atlas UVs.
            let probe = ui
                .painter()
                .layout_no_wrap(" ".into(), plain.font_id.clone(), plain.color);
            if edit.layout.as_ref().is_some_and(|layout| {
                !Arc::ptr_eq(&layout.probe, &probe)
                    || layout.width != wrap_width
                    || layout.syntax != theme.syntax
                    || layout.lang != lang
            }) {
                edit.layout = None;
            }
            let layout = edit.layout.get_or_insert_with(|| {
                Box::new(CodeLayout {
                    probe,
                    width: wrap_width,
                    syntax: theme.syntax,
                    lang: lang.clone(),
                    batches: Vec::new(),
                })
            });
            return layout.layout(ui, text, plain);
        }
        edit.layout = None;
        // TextEdit cursor indices refer to the literal buffer, including blank lines.
        let mut cursor = 0;
        if !is_math {
            let code =
                rich::visible_code(ui, cache, edit.content.start, text, &lang, mono_size * 1.58);
            for (range, kind) in code.spans(0..text.len()) {
                if cursor < range.start {
                    job.append(&text[cursor..range.start], 0.0, format(p.text_primary));
                }
                cursor = range.end;
                job.append(&text[range], 0.0, format(theme.syntax.color(kind)));
            }
        }
        if cursor < text.len() || text.is_empty() {
            job.append(&text[cursor..], 0.0, format(p.text_primary));
        }
        layout_code_job(ui, job)
    };
    let inner = egui::Frame::new()
        .fill(p.code_bg)
        .stroke(Stroke::new(1.0, p.accent))
        .corner_radius(theme.radius(6))
        .inner_margin(egui::Margin {
            left: 14,
            right: 14,
            top: (header_h + 10.0) as i8,
            bottom: 12,
        })
        .show(ui, |ui| {
            ui.set_width((width - 30.0).max(80.0));
            let out = egui::TextEdit::multiline(&mut edit.buffer)
                .id(edit_id)
                .frame(egui::Frame::NONE)
                .margin(egui::Margin::symmetric(0, 0))
                .desired_width((width - 30.0).max(80.0))
                .desired_rows(1)
                .font(FontId::new(mono_size, fonts::mono()))
                .text_color(p.text_primary)
                .lock_focus(true)
                .layouter(&mut layouter)
                .show(ui);
            crate::selection::editor_bytes(&out, &edit.buffer, edit.content.start)
        });
    let rect = inner.response.rect;
    let label = if edit.is_math {
        "MATH · LaTeX".to_string()
    } else if lang.is_empty() {
        "TEXT".to_string()
    } else {
        lang.to_uppercase()
    };
    ui.painter().text(
        Pos2::new(rect.left() + 14.0, rect.top() + header_h / 2.0 + 4.0),
        Align2::LEFT_CENTER,
        label,
        FontId::new(10.5, fonts::ui_semibold()),
        p.text_tertiary,
    );
    ui.painter().text(
        Pos2::new(rect.right() - 14.0, rect.top() + header_h / 2.0 + 4.0),
        Align2::RIGHT_CENTER,
        "Esc to finish",
        FontId::new(10.5, fonts::ui()),
        p.text_tertiary,
    );
    edit.editor_rect = Some(rect);
    (rect.height(), rect, inner.inner)
}

// ---------------------------------------------------------------------------
// Inline edit lifecycle
// ---------------------------------------------------------------------------

/// Structural Enter and Shift+Enter are consumed before the inline TextEdit
/// processes events. The slash menu, code and math editors are untouched:
/// they are not inline edits, or the slash menu consumes Enter in its own
/// handler.
pub(super) fn handle_inline_enter(
    ctx: &egui::Context,
    doc: &mut OpenDoc,
    parse_service: &ParseService,
    view: &mut VisualViewState,
) {
    if view.slash.is_some() {
        return;
    }
    let mut handle_enter: Option<bool> = None;
    if let Some(edit) = view.active_edit.as_ref() {
        let edit_id = Id::new(("liltmd-visual-inline", edit.content.start));
        let focused = ctx.memory(|m| m.has_focus(edit_id));
        if focused {
            let supported = if edit.synthetic_empty {
                doc.parsed
                    .blocks
                    .get(edit.top_block)
                    .map(|b| match &b.kind {
                        BlockKind::List(list) => list
                            .items
                            .iter()
                            .any(|item| item.content_start == edit.content.start),
                        _ => false,
                    })
                    .unwrap_or(false)
            } else {
                doc.parsed
                    .blocks
                    .get(edit.top_block)
                    .and_then(|b| find_leaf_in_block_by_start(b, edit.content.start))
                    .map(|b| {
                        matches!(
                            b.kind,
                            BlockKind::Paragraph { .. } | BlockKind::Heading { .. }
                        )
                    })
                    .unwrap_or(false)
            };
            if supported {
                handle_enter = take_inline_enter_key(ctx);
            }
        }
    }
    let Some(shift) = handle_enter else {
        return;
    };
    if shift {
        let insert = hard_break_for_text(&doc.parsed_text).to_string();
        if let Some(edit) = view.active_edit.as_mut() {
            let total = edit.buffer.chars().count();
            let (mut lo, mut hi) = edit
                .selection_chars
                .unwrap_or_else(|| (edit.last_caret.min(total), edit.last_caret.min(total)));
            lo = lo.min(total);
            hi = hi.min(total);
            if hi < lo {
                std::mem::swap(&mut lo, &mut hi);
            }
            let b_lo = char_to_byte(&edit.buffer, lo).min(edit.buffer.len());
            let b_hi = char_to_byte(&edit.buffer, hi).min(edit.buffer.len());
            edit.buffer.replace_range(b_lo..b_hi, &insert);
            let caret = byte_to_char(&edit.buffer, b_lo + insert.len());
            edit.pending_cursor = Some(caret);
            edit.restore_selection = None;
            edit.select_all = false;
            edit.selection_chars = None;
            edit.focus_requested = true;
            edit.last_caret = caret;
        }
    } else {
        let data = view.active_edit.as_ref().map(|edit| {
            let total = edit.buffer.chars().count();
            let caret = edit.last_caret.min(total);
            let content = edit.content.clone();
            let selection = edit.selection_chars.and_then(|(a, b)| {
                let a = a.min(total);
                let b = b.min(total);
                if a == b {
                    return None;
                }
                let (lo, hi) = if a < b { (a, b) } else { (b, a) };
                let b_lo = char_to_byte(&edit.buffer, lo).min(edit.buffer.len());
                let b_hi = char_to_byte(&edit.buffer, hi).min(edit.buffer.len());
                Some(content.start.saturating_add(b_lo)..content.start.saturating_add(b_hi))
            });
            let split = selection.as_ref().map(|r| r.start).unwrap_or_else(|| {
                content
                    .start
                    .saturating_add(char_to_byte(&edit.buffer, caret))
                    .min(content.end)
            });
            (edit.top_block, content, caret, split, selection)
        });
        if let Some((top_block, content, caret, split, selection)) = data {
            if let Some(new_edit) =
                apply_structural_enter(doc, parse_service, top_block, &content, split, selection)
            {
                view.active_edit = Some(new_edit);
                view.slash = None;
            } else if let Some(edit) = view.active_edit.as_mut() {
                let byte = char_to_byte(&edit.buffer, caret);
                edit.buffer.insert(byte, '\n');
                let new_caret = byte_to_char(&edit.buffer, byte + 1);
                edit.pending_cursor = Some(new_caret);
                edit.focus_requested = true;
            }
        }
    }
}

// Cards show one space for blank lines and a single LF for CRLF. TextEdit
// counts the literal characters instead. Translate only on activation.
fn code_cursor(source: &str, mut rendered: usize) -> usize {
    let mut offset = 0;
    for raw in source.split_inclusive('\n') {
        let line = raw.strip_suffix('\n').unwrap_or(raw);
        let len = line.strip_suffix('\r').unwrap_or(line).chars().count();
        if rendered <= len.max(1) {
            return offset + rendered.min(len);
        }
        rendered -= len.max(1) + 1;
        offset += raw.chars().count();
    }
    offset
}

/// Turn a click on a rendered leaf into an inline or code edit on that block.
#[allow(clippy::too_many_arguments)]
pub(super) fn handle_leaf_clicks(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    text: &str,
    parsed: &ParsedDoc,
    revision: u64,
    current: bool,
    block_out: &BlockOutput,
    active_edit_slot: &mut Option<InlineEdit>,
    code_edit_slot: &mut Option<CodeEdit>,
) {
    for hit in &block_out.leaves {
        let hit_resp = ui.interact(
            hit.rect,
            Id::new((
                "liltmd-leaf-hit",
                hit.block.range.start,
                hit.block
                    .editable_content()
                    .map(|r| r.start)
                    .unwrap_or(hit.block.range.start),
            )),
            Sense::click(),
        );
        let hit_hovered = hit_resp.hovered();
        let hit_clicked = hit_resp.clicked();
        if hit_hovered {
            let _ = hit_resp.on_hover_cursor(CursorIcon::Text);
        }
        if current && hit_clicked {
            let pointer = ui
                .input(|inp| inp.pointer.interact_pos())
                .unwrap_or(hit.rect.center());
            // Translate the click into a buffer character offset. With
            // markers visible the galley text equals the buffer; with
            // markers hidden the visible text has markers removed and
            // math substituted, so the same job is rebuilt together
            // with its visible-character -> byte map.
            let cursor_char = if let Some((pos, galley, content)) = &hit.galley {
                let local = pointer - *pos;
                let rendered_idx = galley.cursor_from_pos(local).index.0;
                let len = content.end.saturating_sub(content.start).min(text.len());
                if matches!(hit.block.kind, BlockKind::CodeBlock(_)) {
                    Some(code_cursor(&text[content.clone()], rendered_idx))
                } else if typography.show_markers {
                    Some(rendered_idx.min(len))
                } else {
                    let base = rich::InlineBase::body(theme, typography, false);
                    let (_job, map) = rich::inline_job_mapped(
                        &text[content.clone()],
                        &(0..len),
                        theme,
                        typography,
                        &base,
                        f32::INFINITY,
                        true,
                    );
                    let byte = mapped_click_byte(&map, rendered_idx, len);
                    Some(byte_to_char(&text[content.clone()], byte))
                }
            } else {
                None
            };
            let leaf = hit.block.clone();
            let anchor = leaf
                .editable_content()
                .map(|c| c.start)
                .unwrap_or(leaf.range.start);
            let top_idx = parsed
                .top_level_index_at(anchor)
                .or_else(|| parsed.top_level_index_at(leaf.range.start))
                .unwrap_or(0);
            match leaf_action(&leaf) {
                LeafAction::Inline => {
                    if let Some(content) = leaf_editable_content(&leaf) {
                        start_inline_edit(
                            active_edit_slot,
                            top_idx,
                            &leaf,
                            content,
                            text,
                            revision,
                            cursor_char,
                            false,
                        );
                    }
                }
                LeafAction::Code { .. } => {
                    start_code_edit(code_edit_slot, top_idx, &leaf, text, revision, cursor_char);
                }
                LeafAction::None => {}
            }
            break;
        }
    }
}

/// Commit inline buffer edits as a minimal transaction against the document.
/// Returns whether the document structure changed.
pub(super) fn commit_inline_edit(
    edit: &mut InlineEdit,
    doc: &mut OpenDoc,
    parse_service: &ParseService,
    close_inline: &mut bool,
) -> bool {
    let mut structure_changed = false;
    if edit.buffer != edit.original {
        // Allocation guard: the inline editor is for paragraphs/headings;
        // if a stale slot carries another kind, close instead of editing.
        if !matches!(
            edit.block.kind,
            BlockKind::Paragraph { .. } | BlockKind::Heading { .. }
        ) && !edit.synthetic_empty
        {
            *close_inline = true;
        }
        let label = if matches!(edit.block.kind, BlockKind::Heading { .. }) {
            "Edit heading"
        } else {
            "Edit text"
        };
        if let Some(tx) =
            tx_for_buffer_diff(&edit.original, &edit.buffer, edit.content.start, label)
        {
            if apply_tx(doc, parse_service, tx) {
                edit.original = edit.buffer.clone();
                edit.base_rev = doc.doc.revision();
                structure_changed = true;
            }
        }
    }
    structure_changed
}

/// Re-validate an inline edit's ranges against the freshly parsed document.
/// Returns true when the edit should be closed.
pub(super) fn revalidate_inline_edit(
    edit: &mut InlineEdit,
    doc: &OpenDoc,
    structure_changed: bool,
) -> bool {
    let current_parsed = &doc.parsed;
    if current_parsed.blocks.is_empty() {
        if edit.buffer.is_empty() {
            // Still an empty document.
            edit.content = 0..0;
            false
        } else {
            true
        }
    } else if structure_changed || doc.parsed_is_current() {
        let old_start = edit.content.start;
        let mut rebound = false;
        if edit.synthetic_empty {
            if edit.buffer.is_empty() {
                // Still waiting for text in the empty paragraph slot.
                rebound = true;
            } else if let Some((top, leaf)) = find_editable_leaf(current_parsed, old_start) {
                if let Some(content) = leaf_editable_content(leaf) {
                    let text_now = doc.doc.text();
                    if text_now.get(content.clone()) == Some(edit.buffer.as_str()) {
                        edit.top_block = top;
                        edit.block = leaf.clone();
                        edit.content = content;
                        edit.synthetic_empty = false;
                        rebound = true;
                    } else {
                        rebound =
                            try_rebind_inline_edit(edit, current_parsed, &text_now, old_start);
                    }
                }
            } else {
                let text_now = doc.doc.text();
                rebound = try_rebind_inline_edit(edit, current_parsed, &text_now, old_start);
            }
        } else {
            let leaf = current_parsed
                .blocks
                .get(edit.top_block)
                .and_then(|b| find_leaf_in_block_by_start(b, edit.content.start));
            match leaf {
                Some(b) => {
                    edit.block = b.clone();
                    edit.content = leaf_editable_content(b).unwrap();
                    rebound = true;
                }
                None => {
                    let text_now = doc.doc.text();
                    rebound = try_rebind_inline_edit(edit, current_parsed, &text_now, old_start);
                }
            }
        }
        !rebound
    } else {
        false
    }
}

/// Commit code/math editor changes and report whether the edit is still valid.
pub(super) fn commit_code_edit(
    edit: &mut CodeEdit,
    doc: &mut OpenDoc,
    parse_service: &ParseService,
) -> bool {
    if edit.buffer != edit.original {
        let label = if edit.is_math {
            "Edit math"
        } else {
            "Edit code"
        };
        if let Some(tx) =
            tx_for_buffer_diff(&edit.original, &edit.buffer, edit.content.start, label)
        {
            if apply_tx(doc, parse_service, tx) {
                edit.original = edit.buffer.clone();
                edit.base_rev = doc.doc.revision();
            }
        }
    }
    doc.parsed
        .blocks
        .get(edit.top_block)
        .map(|b| match &b.kind {
            BlockKind::CodeBlock(cb) if !edit.is_math => cb.content.start == edit.content.start,
            BlockKind::MathBlock { content, .. } if edit.is_math => {
                content.start == edit.content.start
            }
            _ => false,
        })
        .unwrap_or(false)
}
