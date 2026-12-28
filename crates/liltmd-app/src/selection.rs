//! Only the active pane owns an editable selection. Other panes paint a copy
//! of its byte range without changing focus, clipboard contents or cursors.
use crate::workspace::Pane;
use eframe::egui::{self, text::CCursor, text_selection::CCursorRange, Galley, Ui};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Debug, Default)]
pub struct SelectionSync {
    owner: Option<Pane>,
    snapshot: (u64, u64),
    bytes: Option<Range<usize>>,
    anchor: Option<Endpoint>,
    primary: Option<Endpoint>,
    closest: Option<(f32, Endpoint)>,
}

// At a hidden marker the end of the previous glyph and the beginning of
// the next are different source offsets. Use the inside edge at both ends.
#[derive(Clone, Copy, Debug)]
struct Endpoint {
    label: egui::Id,
    cursor: CCursor,
    before: usize,
    after: usize,
}

impl SelectionSync {
    pub fn bind(&mut self, owner: Option<Pane>, id: u64, revision: u64) {
        if self.owner != owner || self.snapshot != (id, revision) {
            *self = Self {
                owner,
                snapshot: (id, revision),
                ..Default::default()
            };
        }
    }

    pub fn mirror(&self, pane: Pane) -> Option<Range<usize>> {
        self.bytes.clone().filter(|_| self.owner != Some(pane))
    }

    pub fn report(&mut self, ui: &Ui, pane: Pane, bytes: Option<Range<usize>>) {
        if self.owner == Some(pane) && self.bytes != bytes {
            self.bytes = bytes;
            ui.ctx().request_repaint();
        }
    }

    pub fn begin_preview(&mut self, ui: &Ui) {
        self.closest = None;
        if ui.input(|i| {
            (i.pointer.primary_pressed() && !i.modifiers.shift) || i.key_pressed(egui::Key::Escape)
        }) {
            self.anchor = None;
            self.primary = None;
            self.report(ui, Pane::Preview, None);
        }
    }

    pub fn end_preview(&mut self, ui: &Ui) {
        if let (Some(a), Some((_, b))) = (self.anchor, self.closest.take()) {
            self.primary = Some(b);
            let bytes = a.after.min(b.after)..a.before.max(b.before);
            let collapsed = a.label == b.label && a.cursor.index == b.cursor.index;
            self.report(
                ui,
                Pane::Preview,
                (!collapsed && !bytes.is_empty()).then_some(bytes),
            );
        }
    }

    /// egui owns Preview's multi-label selection and copy handling, but does
    /// not expose its offsets. Track the two cursor hits in document space.
    pub fn label(
        &mut self,
        ui: &Ui,
        response: &egui::Response,
        pos: egui::Pos2,
        galley: &Galley,
        map: impl FnOnce() -> Vec<Range<usize>>,
    ) {
        if self.owner != Some(Pane::Preview) {
            return;
        }
        let (pointer, pressed, down, shift) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.modifiers.shift,
            )
        });
        let granular = response.double_clicked() || response.triple_clicked();
        let (distance, range) = if down || granular {
            let Some(pointer) = pointer else { return };
            if (pressed && !response.hovered()) || (!pressed && self.anchor.is_none()) {
                return;
            }
            let distance = response.interact_rect.distance_sq_to_pos(pointer);
            if self.closest.is_some_and(|(d, _)| d <= distance) {
                return;
            }
            let cursor = galley.cursor_from_pos(pointer - pos);
            let mut state = egui::text_selection::TextCursorState::default();
            state.pointer_interaction(ui, response, cursor, galley, down);
            (
                distance,
                state
                    .char_range()
                    .unwrap_or_else(|| CCursorRange::one(cursor)),
            )
        } else {
            let (Some(anchor), Some(tip)) = (self.anchor, self.primary) else {
                return;
            };
            if tip.label != response.id {
                return;
            }
            // Like egui, clip a multi-label selection to the primary label for navigation.
            let secondary = if anchor.label == response.id {
                anchor.cursor
            } else if anchor.after < tip.after {
                CCursor::new(0)
            } else {
                galley.end()
            };
            let mut range = CCursorRange::two(secondary, tip.cursor);
            let os = ui.ctx().os();
            let mut changed = false;
            ui.input(|i| {
                for event in &i.events {
                    changed |= range.on_event(os, event, galley, response.id);
                }
            });
            if !changed {
                return;
            }
            if range.secondary != secondary {
                self.anchor = None;
            }
            (0.0, range)
        };
        let map = map();
        let (Some(first), Some(last)) = (map.first(), map.last()) else {
            return;
        };
        let endpoint = |cursor: CCursor| Endpoint {
            label: response.id,
            cursor,
            before: cursor
                .index
                .0
                .checked_sub(1)
                .and_then(|n| map.get(n))
                .map_or(first.start, |r| r.end),
            after: map.get(cursor.index.0).map_or(last.end, |r| r.start),
        };
        if granular || (pressed && !shift) || self.anchor.is_none() {
            self.anchor = Some(endpoint(range.secondary));
        }
        self.closest = Some((distance, endpoint(range.primary)));
    }
}

pub fn editor_bytes(
    output: &egui::text_edit::TextEditOutput,
    buffer: &str,
    base: usize,
) -> Option<Range<usize>> {
    // TextEdit keeps painting its selection when the OS window loses focus.
    let response = &output.response;
    let range = output
        .cursor_range
        .filter(|r| !r.is_empty() && response.ctx.memory(|m| m.has_focus(response.id)))?;
    let [start, end] = range.sorted_cursors();
    let offset = |cursor: CCursor| {
        base + buffer
            .char_indices()
            .nth(cursor.index.0)
            .map_or(buffer.len(), |(i, _)| i)
    };
    Some(offset(start)..offset(end))
}

pub fn paint(galley: &mut Arc<Galley>, visuals: &egui::Visuals, chars: Range<usize>) {
    if !chars.is_empty() {
        let range = CCursorRange::two(CCursor::new(chars.start), CCursor::new(chars.end));
        egui::text_selection::visuals::paint_text_selection(galley, visuals, &range, None);
    }
}
