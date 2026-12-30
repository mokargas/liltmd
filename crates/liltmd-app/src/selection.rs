//! Only the active pane owns an editable selection. Other panes paint a copy
//! of its byte range without changing focus, clipboard contents or cursors.
use crate::{theme::Theme, widgets, workspace::Pane};
use eframe::egui::{self, text::CCursor, text_selection::CCursorRange, Galley, Rect, Ui};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Debug, Default)]
pub struct SelectionSync {
    owner: Option<Pane>,
    mirror_enabled: bool,
    snapshot: (u64, u64),
    bytes: Option<Range<usize>>,
    anchor: Option<Endpoint>,
    primary: Option<Endpoint>,
    closest: Option<(f32, Endpoint)>,
    toolbar: Option<PreviewToolbar>,
}

#[derive(Clone, Debug)]
struct PreviewToolbar {
    text: String,
    selection: Rect,
    bounds: Rect,
}

// Registered after egui's label selection plugin. Its settled text is exactly
// what Ctrl+C copies, including line breaks across multiple rendered labels.
#[derive(Default)]
pub struct PreviewText {
    capture: bool,
    settled: Option<String>,
}

impl egui::Plugin for PreviewText {
    fn debug_name(&self) -> &'static str {
        "PreviewText"
    }

    fn on_end_pass(&mut self, ui: &mut Ui) {
        self.settled = None;
        if !std::mem::take(&mut self.capture) {
            return;
        }
        self.settled = ui.ctx().output(|out| {
            out.commands.iter().rev().find_map(|cmd| match cmd {
                egui::OutputCommand::TextSelectionSettled(text) => Some(text.clone()),
                _ => None,
            })
        });
        if self.settled.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

// At a hidden marker the end of the previous glyph and the beginning of
// the next are different source offsets. Use the inside edge at both ends.
#[derive(Clone, Copy, Debug)]
struct Endpoint {
    label: egui::Id,
    cursor: CCursor,
    rect: Rect,
    before: usize,
    after: usize,
}

impl SelectionSync {
    pub fn bind(&mut self, owner: Option<Pane>, id: u64, revision: u64, mirror_enabled: bool) {
        if self.owner != owner || self.snapshot != (id, revision) {
            *self = Self {
                owner,
                snapshot: (id, revision),
                ..Default::default()
            };
        }
        self.mirror_enabled = mirror_enabled;
    }

    pub fn mirror(&self, pane: Pane) -> Option<Range<usize>> {
        self.bytes
            .clone()
            .filter(|_| self.mirror_enabled && self.owner != Some(pane))
    }

    pub fn report(&mut self, ui: &Ui, pane: Pane, bytes: Option<Range<usize>>) {
        if self.owner == Some(pane) && self.bytes != bytes {
            self.bytes = bytes;
            ui.ctx().request_repaint();
        }
    }

    pub fn begin_preview(&mut self, ui: &Ui) {
        self.closest = None;
        if let Some(toolbar) = &self.toolbar {
            if ui.input(|i| {
                i.key_pressed(egui::Key::Escape)
                    || i.smooth_scroll_delta != egui::Vec2::ZERO
                    || (i.pointer.any_pressed()
                        && !i
                            .pointer
                            .interact_pos()
                            .is_some_and(|p| toolbar.bounds.contains(p)))
            }) {
                self.toolbar = None;
            }
        }
        let new_press = ui.input(|i| i.pointer.primary_pressed() && !i.modifiers.shift);
        if new_press || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            // egui 0.38 only marks a drag dirty when the cursor range changes
            // after `cursor_for`. With an old selection still registered,
            // `cursor_for` collapses it on press before `old_range` is read,
            // so a plain drag never emits `TextSelectionSettled`. Start each
            // new press from no egui label selection.
            if new_press {
                if let Some(plugin) = ui
                    .ctx()
                    .plugin_opt::<egui::text_selection::LabelSelectionState>()
                {
                    plugin.lock().clear_selection();
                }
            }
            self.anchor = None;
            self.primary = None;
            self.report(ui, Pane::Preview, None);
        }
    }

    pub fn end_preview(&mut self, ui: &Ui) {
        if let (Some(a), Some((_, b))) = (self.anchor, self.closest.take()) {
            self.toolbar = None;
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

    /// Returns a Find query when requested. Keep the settled text through the
    /// button press: egui clears its label selection before the button release.
    pub fn preview_actions(
        &mut self,
        ui: &Ui,
        theme: &Theme,
        frame: egui::Frame,
        viewport: Rect,
    ) -> Option<String> {
        use egui_phosphor::regular as ic;
        if self.owner != Some(Pane::Preview) {
            return None;
        }
        if let (Some(a), Some(b)) = (self.anchor, self.primary) {
            if self.bytes.is_some() && !ui.input(|i| i.pointer.primary_down()) {
                let text = ui.ctx().with_plugin(|plugin: &mut PreviewText| {
                    plugin.capture = true;
                    plugin.settled.take()
                });
                if let Some(text) = text.flatten() {
                    self.toolbar = Some(PreviewToolbar {
                        text,
                        selection: a.rect.union(b.rect),
                        bounds: Rect::NOTHING,
                    });
                }
            }
        }
        let toolbar = self.toolbar.as_mut()?;
        let selection = toolbar.selection;
        let gap = 6.0 * theme.unit();
        let above = selection.top() - viewport.top()
            >= theme.control_height() + frame.total_margin().sum().y + gap;
        let (pivot, pos) = if above {
            (
                egui::Align2::CENTER_BOTTOM,
                selection.center_top() - egui::vec2(0., gap),
            )
        } else {
            (
                egui::Align2::CENTER_TOP,
                selection.center_bottom() + egui::vec2(0., gap),
            )
        };
        let mut copy = false;
        let mut find = false;
        let area = egui::Area::new(egui::Id::new("preview-selection-toolbar"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos)
            .constrain_to(viewport)
            .show(ui.ctx(), |ui| {
                frame.show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = theme.unit();
                        copy = widgets::toolbar_button(
                            ui,
                            theme,
                            ic::COPY,
                            Some("Copy"),
                            "Copy selected text",
                            false,
                        )
                        .clicked();
                        find = widgets::toolbar_button(
                            ui,
                            theme,
                            ic::MAGNIFYING_GLASS,
                            Some("Find"),
                            "Find selected text",
                            false,
                        )
                        .clicked();
                    });
                });
            });
        toolbar.bounds = area.response.rect;
        if copy || find || (self.bytes.is_none() && ui.input(|i| i.pointer.any_released())) {
            let text = self.toolbar.take()?.text;
            if find {
                return Some(text);
            }
            if copy {
                ui.ctx().copy_text(text);
            }
        }
        None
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
        let (pointer, pressed, down, released, shift) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.modifiers.shift,
            )
        });
        let granular = response.double_clicked() || response.triple_clicked();
        let (distance, range) = if down || released || granular {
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
            rect: galley.pos_from_cursor(cursor).translate(pos.to_vec2()),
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
