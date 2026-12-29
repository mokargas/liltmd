use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{self, Align2, CursorIcon, FontId, Id, Pos2, Rect, Sense, Stroke, Ui, Vec2};
use liltmd_core::edit as edit_ops;
use liltmd_core::markdown::BlockKind;
use liltmd_core::Transaction;

use crate::doc::{OpenDoc, ParseService};
use crate::rich::{self, BlockOutput, LeafEditor, RenderCtx, RenderMode};
use crate::sync::SyncState;
use crate::theme::{Theme, TypographySettings};
use crate::views::table_ui::{self, TableUiState};
use crate::widgets;

use super::edit_state::{
    apply_tx, empty_inline_edit, inject_synthetic_leaf, start_demo_slash, start_empty_edit,
    BlockMenuState, DragState, VisualViewState,
};
use super::editor::{
    commit_code_edit, commit_inline_edit, handle_inline_enter, handle_leaf_clicks,
    render_code_editor, revalidate_inline_edit, InlineEditorHook,
};
use super::{menu, slash};

fn prepare_view_for_frame(doc: &OpenDoc, view: &mut VisualViewState, rev: u64) {
    // If another view or undo changed the document while an inline edit is
    // active, close it so ranges never go stale. The exception is an edit
    // reopened by the slash menu on the frame it converts a block: its
    // `base_rev` already equals the new revision, so a mismatch really means
    // a foreign change.
    if let Some(edit) = &view.active_edit {
        if edit.base_rev != rev {
            view.active_edit = None;
            view.slash = None;
        }
    }
    // Loading a fixture invalidates the new document's synthetic empty edit.
    if let Some(demo) = view.pending_demo.take() {
        if demo == "slash" && view.active_edit.is_none() {
            start_demo_slash(view, doc);
        } else if demo == "empty" && view.active_edit.is_none() {
            start_empty_edit(view, doc);
        }
    }
    if let Some(edit) = &mut view.active_edit {
        if edit.editor_rect.is_none() {
            // Freshly reopened (or newly created): make sure it takes focus.
            edit.focus_requested = true;
        }
    }
    if let Some(edit) = &view.code_edit {
        if edit.base_rev != rev {
            view.code_edit = None;
        }
    }
}

fn update_drag_drop(
    ui: &Ui,
    drag: &mut Option<DragState>,
    blocks: &[(usize, Rect)],
    block_count: usize,
    viewport: Rect,
    col_width: f32,
    theme: &Theme,
) -> Option<(usize, usize)> {
    let from = drag.as_ref()?.from;
    let (pointer, released, cancelled) = ui.input(|i| {
        (
            i.pointer.interact_pos(),
            i.pointer.primary_released(),
            !i.focused || i.key_pressed(egui::Key::Escape),
        )
    });
    if cancelled || !ui.input(|i| i.pointer.primary_down()) {
        *drag = None;
        if cancelled || !released {
            return None;
        }
    }
    let pointer = pointer.filter(|pos| viewport.contains(*pos))?;
    if !released {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    }

    // Only rendered blocks have screen coordinates. Their indices still refer
    // to the full document, even when the scroll area skips a long prefix.
    let split = blocks.partition_point(|(_, r)| r.center().y <= pointer.y);
    let (before, after) = blocks.split_at(split);
    let (gap, start) = match (before.last(), after.first()) {
        (Some((i, a)), Some((j, b))) if *i + 1 == *j => {
            (*j, Pos2::new(b.left(), (a.bottom() + b.top()) * 0.5))
        }
        (None, Some((0, b))) => (0, b.left_top() - Vec2::new(0.0, 6.0)),
        (Some((i, a)), None) if *i + 1 == block_count => {
            (block_count, a.left_bottom() + Vec2::new(0.0, 6.0))
        }
        _ => return None,
    };
    let to = if gap > from { gap - 1 } else { gap };
    if from == to || !viewport.contains(start) {
        return None;
    }
    if released {
        return Some((from, to));
    }

    let painter = ui.painter().with_clip_rect(viewport);
    painter.line_segment(
        [start, start + Vec2::new(col_width, 0.0)],
        Stroke::new(2.0, theme.palette.accent),
    );
    painter.circle_filled(start, 3.0, theme.palette.accent);
    None
}

fn apply_drop_move(
    doc: &mut OpenDoc,
    parse_service: &ParseService,
    sync: &mut SyncState,
    drop_move: Option<(usize, usize)>,
) {
    if let Some((from, to)) = drop_move {
        let current_text = doc.doc.text();
        let current_parsed = doc.parsed.clone();
        if let Some(tx) = edit_ops::move_block(&current_text, &current_parsed, from, to) {
            if apply_tx(doc, parse_service, tx) {
                sync.navigate_to(
                    current_parsed
                        .blocks
                        .get(to)
                        .map(|b| b.range.start)
                        .unwrap_or(0),
                );
            }
        }
    }
}

pub fn show(
    ui: &mut Ui,
    theme: &Theme,
    typography: &TypographySettings,
    doc: &mut OpenDoc,
    sync: &mut SyncState,
    parse_service: &ParseService,
    active: bool,
    focus_mode: bool,
) {
    let p = &theme.palette;
    let pane_rect = ui.max_rect();
    ui.painter().rect_filled(pane_rect, 0.0, p.bg_editor);

    // Take view state out of the document so we can freely borrow the
    // document for commits after rendering.
    let mut view = std::mem::take(&mut doc.visual.view);
    let rev = doc.doc.revision();
    if active {
        prepare_view_for_frame(doc, &mut view, rev);
    } else {
        view.active_edit = None;
        view.code_edit = None;
        view.slash = None;
        view.block_menu = None;
        view.table = Default::default();
        view.drag = None;
    }

    // Structural Enter and Shift+Enter are consumed before the inline
    // TextEdit processes events. The slash menu, code and math editors are
    // untouched: they are not inline edits, or the slash menu consumes Enter
    // in its own handler below.
    if active {
        handle_inline_enter(ui.ctx(), doc, parse_service, &mut view);
    }
    let rev = doc.doc.revision();
    let loading = doc.initial_parse_pending();
    let current = active && doc.parsed_is_current();
    let mut parsed = Arc::clone(&doc.parsed);
    let pane_width = ui.available_width();
    let col_width = (pane_width - 108.0).clamp(260.0, typography.reading_width);
    let layout_key = crate::rich::layout_key(doc.parsed_rev, typography, col_width);
    if view.measured_key != layout_key || view.measured_rev != doc.parsed_rev {
        view.height_cache.clear();
        view.measured_rev = doc.parsed_rev;
        view.measured_key = layout_key;
    }
    let left_margin = ((pane_width - col_width) * 0.5).max(46.0);
    let top_pad = 26.0f32;

    // Programmatic scroll target from the previous layout, including progress
    // inside a tall block.
    let mut applied_target = false;
    let mut target_offset: Option<f32> = None;
    if let Some(target) = sync.pending_target(crate::sync::ViewKind::Visual) {
        if let Some(y) =
            crate::sync::resolve_block_target(&view.positions, target, crate::sync::SCROLL_PROBE)
        {
            let _ = sync.take_pending_target(crate::sync::ViewKind::Visual);
            target_offset = Some(y);
            applied_target = true;
        }
    }

    let scroll_top = view.last_offset;
    let viewport_h = view
        .viewport
        .map(|v| v.height())
        .unwrap_or(ui.available_height());
    let overscan = 900.0f32;

    // Slash-menu keys must be consumed before the inline TextEdit runs,
    // otherwise Enter inserts a newline (closing the menu) and arrows move the
    // caret instead of changing the selected command.
    let slash_active = view.slash.is_some() && view.active_edit.is_some();
    let (slash_down, slash_up, slash_enter, slash_esc) = if slash_active {
        let ctx = ui.ctx();
        (
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)),
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)),
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)),
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)),
        )
    } else {
        (false, false, false, false)
    };

    // Pending work collected during rendering.
    let mut pending_edits: Vec<Transaction> = Vec::new();
    let mut pending_action: Option<(slash::SlashAction, usize, usize)> = None;
    let mut close_inline = false;
    let mut close_code = false;
    let mut toggle_tasks: Vec<Range<usize>> = Vec::new();
    let mut open_block_menu_click: Option<usize> = None;
    let mut menu_action = None;
    let mut positions: Vec<(usize, f32, f32)> = Vec::with_capacity(parsed.blocks.len());
    let mut block_rects: Vec<(usize, Rect)> = Vec::new();

    let scroll_id = Id::new(("visual-scroll", doc.doc.id));
    let mut scroll = egui::ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
    if let Some(y) = target_offset {
        scroll = scroll.vertical_scroll_offset(y);
    }

    let mut code_cache = std::mem::take(&mut view.code_cache);
    crate::rich::trim_code_cache(&mut code_cache, parsed.blocks.len());
    let mut height_cache = std::mem::take(&mut view.height_cache);
    let mut table_state = std::mem::take(&mut view.table);
    let mut active_edit_slot = view.active_edit.take();
    let mut code_edit_slot = view.code_edit.take();
    let mut slash_slot = view.slash.take();
    if let Some(edit) = active_edit_slot.as_mut() {
        if edit.synthetic_empty && !parsed.blocks.is_empty() {
            inject_synthetic_leaf(Arc::make_mut(&mut parsed), edit);
        }
    }
    // An empty document is always ready for typing: if an edit was closed (for
    // example by undoing the last character or the whole document), reopen the
    // synthetic empty edit so the placeholder is live rather than a dead hint.
    if active
        && !loading
        && parsed.blocks.is_empty()
        && active_edit_slot.is_none()
        && code_edit_slot.is_none()
        && view.pending_demo.is_none()
    {
        active_edit_slot = Some(empty_inline_edit(rev));
    }
    let text = Arc::clone(&doc.parsed_text);
    let mut editor_rect_this_frame: Option<Rect> = None;
    let mut code_rect_this_frame: Option<Rect> = None;
    let mut selected = None;
    let mut drag = view
        .drag
        .take()
        .filter(|d| current && !focus_mode && d.base_rev == rev);
    let mut keyboard_move = None;
    let handle_id = |i: usize| Id::new(("liltmd-block-handle", doc.doc.id, i));

    let output = scroll.show(ui, |ui| {
        ui.painter().rect_filled(ui.max_rect(), 0.0, p.bg_editor);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.add_space(left_margin);
            ui.vertical(|ui| {
                ui.set_width(col_width);
                ui.add_space(top_pad);
                let mut y = top_pad;

                if parsed.blocks.is_empty() {
                    if loading {
                        // Large file opened from disk: keep the empty-document
                        // placeholder non-interactive until the worker parse lands.
                        let galley = ui.painter().layout_no_wrap(
                            "Loading document…".to_string(),
                            FontId::new(
                                rich::InlineBase::body(theme, typography, false).size,
                                typography.body_italic_family(),
                            ),
                            p.text_tertiary,
                        );
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new(col_width, galley.size().y.max(28.0)),
                            Sense::hover(),
                        );
                        ui.painter().galley(
                            Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.0),
                            galley,
                            p.text_tertiary,
                        );
                        ui.add_space(90.0);
                        return;
                    }
                    // Empty document: show a click-to-write placeholder.
                    let is_editing = active_edit_slot.is_some();
                    if is_editing {
                        let edit = active_edit_slot.as_mut().unwrap();
                        let mut hook = InlineEditorHook { edit, theme, typo: typography, show_markers: true };
                        let block = hook.edit.block.clone();
                        let content = hook.edit.content.clone();
                        let h = hook.render(ui, &block, &content, col_width);
                        positions.push((0, top_pad, h));
                        if let Some(r) = hook.edit.editor_rect { editor_rect_this_frame = Some(r); }
                        if hook.edit.close { close_inline = true; }
                    } else {
                        let hint = "Start writing…  Type / for commands";
                        let base = rich::InlineBase::body(theme, typography, false);
                        let galley = ui.painter().layout_no_wrap(
                            hint.to_string(),
                            FontId::new(base.size, typography.body_italic_family()),
                            p.text_tertiary,
                        );
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(col_width, galley.size().y.max(28.0)), Sense::click());
                        ui.painter().galley(Pos2::new(rect.left(), rect.center().y - galley.size().y / 2.0), galley, p.text_tertiary);
                        let empty_hovered = resp.hovered();
                        let empty_clicked = active && resp.clicked();
                        if empty_hovered {
                            let _ = resp.on_hover_cursor(CursorIcon::Text);
                        }
                        if empty_clicked {
                            start_empty_edit(&mut view, doc);
                            // Move the freshly created edit into the slot so it
                            // renders next frame.
                            active_edit_slot = view.active_edit.take();
                        }
                        let _ = rect;
                    }
                    ui.add_space(90.0);
                    return;
                }

                let last_idx = parsed.blocks.len() - 1;
                for (i, block) in parsed.blocks.iter().enumerate() {
                    let prev = if i > 0 { parsed.blocks.get(i - 1) } else { None };
                    let gap = if i == 0 { 0.0 } else { rich::block_gap(typography, prev.unwrap(), Some(block)) };
                    if gap > 0.0 {
                        ui.add_space(gap);
                        y += gap;
                    }
                    let top = y;
                    let est = height_cache
                        .get(&block.range.start)
                        .copied()
                        .unwrap_or_else(|| {
                            if let BlockKind::MathBlock { content, .. } = &block.kind {
                                let src = text.get(content.clone()).unwrap_or("");
                                rich::estimate_math_height(ui, src, typography)
                            } else {
                                rich::estimate_block_height(&text, block, typography, col_width)
                            }
                        });
                    let visible = top + est >= scroll_top - overscan && top <= scroll_top + viewport_h + overscan;
                    if !visible {
                        ui.add_space(est);
                        y += est;
                        positions.push((block.range.start, top, est));
                        // Remember the estimate so off-screen blocks (notably
                        // measured math) are not re-estimated every frame.
                        height_cache.insert(block.range.start, est);
                        continue;
                    }

                    let mut block_out = BlockOutput::default();
                    let is_table = matches!(block.kind, BlockKind::Table(_));
                    let is_code = matches!(&block.kind, BlockKind::CodeBlock(cb) if !cb.info.eq_ignore_ascii_case("mermaid"));
                    let is_math = matches!(block.kind, BlockKind::MathBlock { .. });
                    let editing_here = active_edit_slot.as_ref().map(|e| e.top_block == i).unwrap_or(false);
                    let code_editing_here = code_edit_slot.as_ref().map(|e| e.top_block == i).unwrap_or(false);

                    if is_table {
                        let BlockKind::Table(table) = &block.kind else { unreachable!() };
                        let start_cursor = ui.cursor().min;
                        // Only one table is "live" (editable) at a time; other
                        // tables use a scratch state so a click can activate them.
                        let is_live = table_state.top_block == i && (table_state.active() || table_state.keep_alive);
                        let mirror = sync.selection.mirror(crate::workspace::Pane::Visual);
                        let tout = if !current {
                            // Keep the same layout without allowing edits against old cell ranges.
                            ui.scope(|ui| {
                                ui.visuals_mut().disabled_alpha = 1.0;
                                ui.disable();
                                let mut scratch = TableUiState { top_block: i, ..Default::default() };
                                table_ui::show_table(ui, theme, typography, &text, block, table, &mut scratch, col_width, mirror)
                            }).inner
                        } else if is_live {
                            table_ui::show_table(ui, theme, typography, &text, block, table, &mut table_state, col_width, mirror)
                        } else {
                            let mut scratch = TableUiState { top_block: i, ..Default::default() };
                            let out = table_ui::show_table(ui, theme, typography, &text, block, table, &mut scratch, col_width, mirror);
                            if scratch.active() {
                                table_state = scratch;
                            }
                            out
                        };
                        if tout.selection.is_some() {
                            selected = tout.selection;
                        }
                        pending_edits.extend(tout.edits);
                        let end_cursor = ui.cursor().min;
                        block_out.rect = tout.rect;
                        block_out.height = (end_cursor.y - start_cursor.y).max(tout.height);
                        if table_state.top_block == i && table_state.active() {
                            y += block_out.height;
                        } else {
                            y = start_cursor.y + block_out.height;
                        }
                    } else if code_editing_here {
                        let edit = code_edit_slot.as_mut().unwrap();
                        let (h, rect, selection) = render_code_editor(ui, theme, typography, edit, col_width, &mut code_cache);
                        selected = selection;
                        code_rect_this_frame = Some(rect);
                        block_out.rect = rect;
                        block_out.height = h;
                        y += h;
                        if edit.close {
                            close_code = true;
                        }
                    } else if is_code || is_math {
                        let mut ctx = RenderCtx {
                            theme,
                            typo: typography,
                            mode: RenderMode::Visual,
                            selection: &mut sync.selection,
                            column_width: col_width,
                            code_cache: &mut code_cache,
                            quote: false,
                            show_markers: typography.show_markers,
                        };
                        block_out = rich::render_block(ui, &mut ctx, &text, block);
                        y += block_out.height;
                    } else if editing_here {
                        let edit = active_edit_slot.as_mut().unwrap();
                        let mut ctx = RenderCtx {
                            theme,
                            typo: typography,
                            mode: RenderMode::Visual,
                            selection: &mut sync.selection,
                            column_width: col_width,
                            code_cache: &mut code_cache,
                            quote: false,
                            show_markers: typography.show_markers,
                        };
                        let mut hook = InlineEditorHook { edit, theme, typo: typography, show_markers: true };
                        block_out = rich::render_block_with(ui, &mut ctx, &text, block, &mut hook);
                        if let Some(r) = hook.edit.editor_rect {
                            editor_rect_this_frame = Some(r);
                        }
                        if hook.edit.close {
                            close_inline = true;
                        }
                        y += block_out.height;
                    } else {
                        let mut ctx = RenderCtx {
                            theme,
                            typo: typography,
                            mode: RenderMode::Visual,
                            selection: &mut sync.selection,
                            column_width: col_width,
                            code_cache: &mut code_cache,
                            quote: false,
                            show_markers: typography.show_markers,
                        };
                        block_out = rich::render_block(ui, &mut ctx, &text, block);
                        y += block_out.height;
                    }
                    let measured = block_out.height.max(1.0);
                    height_cache.insert(block.range.start, measured);
                    positions.push((block.range.start, top, measured));
                    block_rects.push((i, block_out.rect));
                    if !current { continue; }
                    if i == last_idx {
                        // trailing click area to create new blocks is handled by context menu
                    }

                    // Toggle tasks clicked in read mode.
                    if !editing_here && current {
                        toggle_tasks.extend(block_out.task_toggles.iter().cloned());
                    }

                    // Leaf clicks start inline editing.
                    if !editing_here && !code_editing_here && !is_table && active_edit_slot.is_none() && code_edit_slot.is_none() {
                        handle_leaf_clicks(
                            ui,
                            theme,
                            typography,
                            &text,
                            &parsed,
                            rev,
                            current,
                            &block_out,
                            &mut active_edit_slot,
                            &mut code_edit_slot,
                        );
                    }

                    // Right-click opens the block context menu.
                    let pointer = ui.input(|inp| inp.pointer.interact_pos());
                    if let Some(pos) = pointer {
                        if ui.input(|inp| inp.pointer.secondary_clicked()) && block_out.rect.contains(pos) {
                            view.block_menu = Some(BlockMenuState { top_block: i, pos });
                        }
                    }

                    if focus_mode || active_edit_slot.is_some() || code_edit_slot.is_some() { continue; }

                    // Hover tracking for the block gutter handle.
                    let hovered_now = ui.rect_contains_pointer(block_out.rect);
                    if hovered_now {
                        view.hover_block = Some(i);
                    }

                    // Gutter handle: drag to reorder, click to open the block menu.
                    let handle_rect = Rect::from_min_size(
                        Pos2::new(block_out.rect.left() - 30.0, block_out.rect.top() + 2.0),
                        Vec2::splat(22.0),
                    );
                    let handle = widgets::tooltip(
                        ui.interact(handle_rect, handle_id(i), Sense::click_and_drag())
                            .on_hover_cursor(CursorIcon::Grab),
                        "Drag to move, click for block actions, or use Alt+Up/Down",
                    );
                    handle.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Block {} actions", i + 1)));
                    let hov = handle.hovered() || handle.dragged() || handle.has_focus();
                    if hovered_now || hov || handle.clicked() || drag.as_ref().is_some_and(|d| d.from == i) {
                        if hov {
                            ui.painter().rect_filled(handle_rect, theme.radius(4), p.bg_hover);
                        }
                        widgets::focus_ring(ui, theme, handle_rect, handle.has_focus());
                        ui.painter().text(
                            handle_rect.center(),
                            Align2::CENTER_CENTER,
                            egui_phosphor::regular::DOTS_SIX_VERTICAL,
                            widgets::phosphor(15.0),
                            if hov { p.text_primary } else { p.text_tertiary },
                        );
                        if handle.clicked() {
                            open_block_menu_click = Some(i);
                        }
                        if handle.drag_started_by(egui::PointerButton::Primary) {
                            view.block_menu = None;
                            drag = Some(DragState { from: i, base_rev: rev });
                        }
                        if handle.has_focus() && drag.is_none() && view.block_menu.is_none() {
                            if i > 0 && ui.input_mut(|inp| inp.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp)) {
                                keyboard_move = Some((i, i - 1));
                            } else if i < last_idx && ui.input_mut(|inp| inp.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown)) {
                                keyboard_move = Some((i, i + 1));
                            }
                        }
                    }
                    // Subtle hover bar in the gutter.
                    if hovered_now && drag.is_none() {
                        ui.painter().rect_filled(
                            Rect::from_min_size(Pos2::new(block_out.rect.left() - 12.0, block_out.rect.top() + 4.0), Vec2::new(2.0, 14.0)),
                            1.0,
                            widgets::with_alpha(p.accent, 0x66),
                        );
                    }
                }
                ui.add_space(110.0);
            });
        });
    });

    // Drag target computation.
    let drop_move = update_drag_drop(
        ui,
        &mut drag,
        &block_rects,
        parsed.blocks.len(),
        output.inner_rect.intersect(ui.clip_rect()),
        col_width,
        theme,
    );
    if let Some((_, to)) = keyboard_move {
        ui.memory_mut(|m| m.request_focus(handle_id(to)));
    }

    let offset = output.state.offset();
    let viewport = output.inner_rect;

    // ---- Post-render processing -----------------------------------------
    // 1. Toggle tasks clicked in read mode.
    for cb in toggle_tasks {
        if let Some(current) = text.get(cb.clone()) {
            let checked = current == "[x]" || current == "[X]";
            if let Some(tx) = edit_ops::set_task_state(&text, &cb, !checked) {
                apply_tx(doc, parse_service, tx);
            }
        }
    }

    // 2. Commit inline edit changes.
    if let Some(edit) = active_edit_slot.as_mut() {
        slash::sync_slash_state(edit, &mut slash_slot, left_margin, top_pad);
        let structure_changed = commit_inline_edit(edit, doc, parse_service, &mut close_inline);
        // Re-validate the edit target against the fresh parse.
        if revalidate_inline_edit(edit, doc, structure_changed) {
            close_inline = true;
        }
        // Close when clicking outside the editor and the floating toolbar.
        // Only once the editor has actually been painted: the click that opens
        // an edit is processed in the same frame and must not close it again.
        if !close_inline && active_edit_slot.is_some() && editor_rect_this_frame.is_some() {
            let clicked = ui.input(|i| i.pointer.any_click());
            if clicked {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    let in_editor = editor_rect_this_frame
                        .map(|r| r.contains(pos))
                        .unwrap_or(false);
                    let in_toolbar = view.floating_rect.map(|r| r.contains(pos)).unwrap_or(false);
                    let in_slash = slash_slot
                        .as_ref()
                        .map(|s| {
                            let menu_rect = Rect::from_min_size(
                                s.anchor + Vec2::new(0.0, 6.0),
                                Vec2::new(300.0, 360.0),
                            );
                            menu_rect.contains(pos)
                        })
                        .unwrap_or(false);
                    if !in_editor && !in_toolbar && !in_slash && !open_block_menu_click.is_some() {
                        // Clicks on table cells are handled by the table state;
                        // only close if the click wasn't consumed by a new edit.
                        close_inline = true;
                    }
                }
            }
        }
        if close_inline {
            active_edit_slot = None;
            slash_slot = None;
        }
    } else {
        slash_slot = None;
    }
    view.last_editor_rect = editor_rect_this_frame.or(view.last_editor_rect);

    // 3. Commit code/math editor changes.
    if let Some(edit) = code_edit_slot.as_mut() {
        if !commit_code_edit(edit, doc, parse_service) {
            close_code = true;
        }
        if !close_code {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                close_code = true;
            } else if ui.input(|i| i.pointer.any_click()) && edit.editor_rect.is_some() {
                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                    let inside = code_rect_this_frame
                        .map(|r| r.contains(pos))
                        .unwrap_or(false);
                    if !inside {
                        close_code = true;
                    }
                }
            }
        }
        if close_code {
            code_edit_slot = None;
        }
    }

    // 4. Apply table edits.
    for tx in pending_edits.drain(..) {
        apply_tx(doc, parse_service, tx);
    }

    // 5. Slash menu interaction (keyboard + click) and action execution.
    if let Some(mut slash) = slash_slot.take() {
        let cmds = slash::filtered_commands(&slash.query);
        let ctx = ui.ctx().clone();
        if !cmds.is_empty() {
            if slash_down {
                slash.selected = (slash.selected + 1) % cmds.len();
            }
            if slash_up {
                slash.selected = (slash.selected + cmds.len() - 1) % cmds.len();
            }
        }
        slash.selected = slash.selected.min(cmds.len().saturating_sub(1));
        if slash_esc {
            slash_slot = None;
        } else {
            let mut chosen: Option<slash::SlashAction> = None;
            let (menu_rect, clicked) = menu::render_slash_menu(&ctx, theme, &slash, &cmds);
            view.floating_rect = Some(menu_rect);
            if let Some(action) = clicked {
                chosen = Some(action);
            }
            if slash_enter && !cmds.is_empty() {
                if let Some(cmd) = cmds.get(slash.selected) {
                    chosen = Some(cmd.action.clone());
                }
            }
            if let Some(action) = chosen {
                pending_action = Some((action, slash.top_block, slash.slash_byte));
                slash_slot = None;
            } else {
                slash_slot = Some(slash);
            }
        }
    }

    // 6. Floating selection toolbar.
    let mut floating_rect: Option<Rect> = None;
    if let Some(edit) = active_edit_slot.as_mut() {
        if !focus_mode && edit.selection_rect.is_some() && slash_slot.is_none() {
            floating_rect = menu::render_floating_toolbar(ui.ctx(), theme, viewport, edit);
        }
    }
    view.floating_rect = floating_rect;

    // 7. Block menu (opened by handle click or right click).
    if let Some(i) = open_block_menu_click {
        if let Some((_, rect)) = block_rects.iter().find(|(idx, _)| *idx == i) {
            view.block_menu = Some(BlockMenuState {
                top_block: i,
                pos: Pos2::new(rect.left() - 6.0, rect.top() + 24.0),
            });
        }
    }
    if let Some(menu_state) = view.block_menu.clone() {
        let ctx = ui.ctx().clone();
        let (menu_rect, clicked_action) =
            menu::render_block_menu(&ctx, theme, &menu_state, parsed.blocks.len());
        if let Some(action) = clicked_action {
            menu_action = Some(action);
        }
        let clicked_outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .map(|pos| !menu_rect.contains(pos))
                .unwrap_or(false);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) || clicked_outside {
            view.block_menu = None;
        }
        if let Some(action) = menu_action {
            menu::execute_block_action(
                doc,
                parse_service,
                sync,
                &parsed,
                menu_state.top_block,
                action,
            );
            view.block_menu = None;
            active_edit_slot = None;
            code_edit_slot = None;
        }
    }

    // 8. Execute drag reorder.
    if doc.doc.revision() == rev {
        apply_drop_move(doc, parse_service, sync, drop_move.or(keyboard_move));
    }

    // 9. Execute the slash command. The "/query" text is removed from the block
    // where it was typed, then the command is applied to that same block.
    if let Some((action, top_block, slash_byte)) = pending_action.take() {
        slash::execute_pending_action(
            doc,
            parse_service,
            sync,
            action,
            top_block,
            slash_byte,
            &mut active_edit_slot,
            &mut code_edit_slot,
            &mut slash_slot,
        );
        view.block_menu = None;
    }

    // ---- Store state back ------------------------------------------------
    view.code_cache = code_cache;
    view.height_cache = height_cache;
    // Slash conversions may reopen the inline editor directly on the view
    // (heading/paragraph after "Turn into"); keep that edit if no edit was
    // carried over from the current frame.
    view.active_edit = active_edit_slot;
    view.code_edit = code_edit_slot;
    view.slash = slash_slot;
    view.drag = drag;
    view.table = table_state;
    view.last_offset = offset.y;
    view.viewport = Some(viewport);
    view.positions = positions;

    // Sync: report the topmost visible block and intra-block progress when
    // the user scrolled.
    let top_anchor =
        crate::sync::anchor_for_scroll_offset(&view.positions, offset.y, crate::sync::SCROLL_PROBE);
    if applied_target {
        if let Some(anchor) = top_anchor {
            sync.arm_following(crate::sync::ViewKind::Visual, anchor);
        }
    }
    let delta = (offset.y - scroll_top).abs();
    let editing = view.active_edit.is_some() || view.code_edit.is_some() || view.table.active();
    if !applied_target && delta > 0.75 && !editing && !view.positions.is_empty() {
        if let Some(anchor) = top_anchor {
            sync.report_anchor(crate::sync::ViewKind::Visual, anchor);
        }
    }

    let inline_selection = view.active_edit.as_ref().and_then(|edit| {
        let (s, e) = edit.selection_chars?;
        let start = edit.content.start;
        Some(
            start + super::edit_state::char_to_byte(&edit.buffer, s)
                ..start + super::edit_state::char_to_byte(&edit.buffer, e),
        )
    });
    sync.selection.report(
        ui,
        crate::workspace::Pane::Visual,
        selected.or(inline_selection),
    );
    doc.visual.view = view;
}
