use eframe::egui::{self, Align2, FontId, Id, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use liltmd_core::edit as edit_ops;
use liltmd_core::markdown::ParsedDoc;
use liltmd_core::BlockPrefix;

use crate::doc::{OpenDoc, ParseService};
use crate::fonts;
use crate::sync::SyncState;
use crate::theme::Theme;
use crate::widgets;

use super::edit_state::{apply_tx, BlockMenuState, InlineEdit, SlashState};
use super::editor::{format_inline_in_edit, format_link_inline};
use super::slash::{SlashAction, SlashCommand};

#[derive(Clone)]
pub(super) enum BlockMenuAction {
    Heading(Option<u8>),
    Prefix(BlockPrefix),
    Duplicate,
    MoveUp,
    MoveDown,
    Delete,
}

pub(super) fn execute_block_action(
    doc: &mut OpenDoc,
    parse: &ParseService,
    sync: &mut SyncState,
    parsed: &ParsedDoc,
    idx: usize,
    action: BlockMenuAction,
) {
    let text = doc.doc.text();
    let tx = match action {
        BlockMenuAction::Heading(level) => edit_ops::set_heading_level(&text, parsed, idx, level),
        BlockMenuAction::Prefix(prefix) => edit_ops::set_block_prefix(&text, parsed, idx, prefix),
        BlockMenuAction::Duplicate => parsed
            .blocks
            .get(idx)
            .and_then(|b| edit_ops::duplicate_block(&text, b)),
        BlockMenuAction::Delete => parsed
            .blocks
            .get(idx)
            .and_then(|b| edit_ops::delete_block(&text, b)),
        BlockMenuAction::MoveUp => {
            if idx > 0 {
                edit_ops::move_block(&text, parsed, idx, idx - 1)
            } else {
                None
            }
        }
        BlockMenuAction::MoveDown => {
            if idx + 1 < parsed.blocks.len() {
                edit_ops::move_block(&text, parsed, idx, idx + 1)
            } else {
                None
            }
        }
    };
    if let Some(tx) = tx {
        if apply_tx(doc, parse, tx) {
            let target = match action {
                BlockMenuAction::MoveUp => idx.saturating_sub(1),
                BlockMenuAction::MoveDown => {
                    (idx + 1).min(doc.parsed.blocks.len().saturating_sub(1))
                }
                _ => idx.min(doc.parsed.blocks.len().saturating_sub(1)),
            };
            if let Some(b) = doc.parsed.blocks.get(target) {
                sync.navigate_to(b.range.start);
                doc.source.cursor = b.range.start.min(doc.doc.len_bytes());
            }
        }
    }
}

/// Render the slash command menu and report the clicked command, if any.
pub(super) fn render_slash_menu(
    ctx: &egui::Context,
    theme: &Theme,
    slash: &SlashState,
    cmds: &[SlashCommand],
) -> (Rect, Option<SlashAction>) {
    let p = &theme.palette;
    let mut chosen: Option<SlashAction> = None;
    let frame = egui::Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(theme.radius(theme.metrics.radius_md))
        .inner_margin(egui::Margin::same(6))
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 22,
            spread: 0,
            color: p.shadow,
        });
    let area = egui::Area::new(Id::new("liltmd-slash-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(slash.anchor + Vec2::new(0.0, 6.0))
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(300.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(egui_phosphor::regular::MAGNIFYING_GLASS)
                            .font(widgets::phosphor(13.0))
                            .color(p.text_tertiary),
                    );
                    let label = if slash.query.is_empty() {
                        "Type to filter blocks…".to_string()
                    } else {
                        slash.query.clone()
                    };
                    ui.label(
                        RichText::new(label)
                            .font(FontId::new(12.5, fonts::ui_medium()))
                            .color(if slash.query.is_empty() {
                                p.text_tertiary
                            } else {
                                p.text_primary
                            }),
                    );
                });
                ui.add_space(4.0);
                widgets::h_separator(ui, theme);
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("slash-list")
                    .max_height(300.0)
                    .show(ui, |ui| {
                        if cmds.is_empty() {
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("No matching blocks")
                                    .font(FontId::new(12.0, fonts::ui()))
                                    .color(p.text_tertiary),
                            );
                            ui.add_space(10.0);
                        }
                        for (idx, cmd) in cmds.iter().enumerate() {
                            let selected = idx == slash.selected;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(288.0, 36.0), Sense::click());
                            let hovered = resp.hovered();
                            if selected || hovered {
                                ui.painter().rect_filled(
                                    rect,
                                    theme.radius(4),
                                    if selected { p.bg_selected } else { p.bg_hover },
                                );
                            }
                            let icon_color = if selected {
                                p.accent_text
                            } else {
                                p.text_secondary
                            };
                            ui.painter().text(
                                Pos2::new(rect.left() + 22.0, rect.center().y),
                                Align2::CENTER_CENTER,
                                cmd.icon,
                                widgets::phosphor(16.0),
                                icon_color,
                            );
                            ui.painter().text(
                                Pos2::new(rect.left() + 44.0, rect.top() + 12.0),
                                Align2::LEFT_CENTER,
                                cmd.label,
                                FontId::new(13.0, fonts::ui_medium()),
                                p.text_primary,
                            );
                            ui.painter().text(
                                Pos2::new(rect.left() + 44.0, rect.top() + 26.0),
                                Align2::LEFT_CENTER,
                                cmd.hint,
                                FontId::new(11.0, fonts::ui()),
                                p.text_tertiary,
                            );
                            if resp.clicked() {
                                chosen = Some(cmd.action.clone());
                            }
                        }
                    });
            });
        });
    (area.response.rect, chosen)
}

/// Render the floating inline-formatting toolbar above a selection.
pub(super) fn render_floating_toolbar(
    ctx: &egui::Context,
    theme: &Theme,
    viewport: Rect,
    edit: &mut InlineEdit,
) -> Option<Rect> {
    let p = &theme.palette;
    let sel_rect = edit.selection_rect?;
    let toolbar_w = 228.0;
    let x = (sel_rect.center().x - toolbar_w / 2.0).clamp(
        viewport.left() + 8.0,
        (viewport.right() - toolbar_w - 8.0).max(viewport.left() + 8.0),
    );
    // Prefer above the selection; flip below when it would overlap
    // the top of the viewport or the text itself.
    let y = if sel_rect.top() - 42.0 >= viewport.top() + 6.0 {
        sel_rect.top() - 42.0
    } else {
        sel_rect.bottom() + 10.0
    };
    let pos = Pos2::new(x, y);
    let frame = egui::Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(theme.radius(6))
        .inner_margin(egui::Margin::symmetric(4, 3))
        .shadow(egui::Shadow {
            offset: [0, 5],
            blur: 16,
            spread: 0,
            color: p.shadow,
        });
    let area = egui::Area::new(Id::new("liltmd-floating-toolbar"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 1.0;
                    let buttons: [(&str, &str, &str); 5] = [
                        (egui_phosphor::regular::TEXT_B, "**", "Bold (Ctrl+B)"),
                        (egui_phosphor::regular::TEXT_ITALIC, "*", "Italic (Ctrl+I)"),
                        (
                            egui_phosphor::regular::TEXT_STRIKETHROUGH,
                            "~~",
                            "Strikethrough (Ctrl+Shift+X)",
                        ),
                        (egui_phosphor::regular::CODE, "`", "Inline code (Ctrl+E)"),
                        (egui_phosphor::regular::LINK, "", "Link (Ctrl+K)"),
                    ];
                    for (icon, marker, tip) in buttons {
                        if widgets::icon_button_sized(ui, theme, icon, tip, false, 28.0, 15.0)
                            .clicked()
                        {
                            if marker.is_empty() {
                                let _ = format_link_inline(edit);
                            } else {
                                let _ = format_inline_in_edit(edit, marker);
                            }
                        }
                    }
                });
            });
        });
    Some(area.response.rect)
}

/// Render the block context menu and report the chosen action, if any.
pub(super) fn render_block_menu(
    ctx: &egui::Context,
    theme: &Theme,
    menu: &BlockMenuState,
    block_count: usize,
) -> (Rect, Option<BlockMenuAction>) {
    let p = &theme.palette;
    let mut chosen: Option<BlockMenuAction> = None;
    let frame = egui::Frame::new()
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(theme.radius(theme.metrics.radius_md))
        .inner_margin(egui::Margin::same(5))
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 22,
            spread: 0,
            color: p.shadow,
        });
    let area = egui::Area::new(Id::new("liltmd-block-menu"))
        .order(egui::Order::Foreground)
        .fixed_pos(menu.pos)
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(228.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                widgets::section_label(ui, theme, "Turn into");
                for (icon, label, action) in [
                    (
                        egui_phosphor::regular::PARAGRAPH,
                        "Paragraph",
                        BlockMenuAction::Heading(None),
                    ),
                    (
                        egui_phosphor::regular::TEXT_H_ONE,
                        "Heading 1",
                        BlockMenuAction::Heading(Some(1)),
                    ),
                    (
                        egui_phosphor::regular::TEXT_H_TWO,
                        "Heading 2",
                        BlockMenuAction::Heading(Some(2)),
                    ),
                    (
                        egui_phosphor::regular::TEXT_H_THREE,
                        "Heading 3",
                        BlockMenuAction::Heading(Some(3)),
                    ),
                    (
                        egui_phosphor::regular::LIST_BULLETS,
                        "Bullet list",
                        BlockMenuAction::Prefix(BlockPrefix::Bullet),
                    ),
                    (
                        egui_phosphor::regular::LIST_NUMBERS,
                        "Numbered list",
                        BlockMenuAction::Prefix(BlockPrefix::Ordered),
                    ),
                    (
                        egui_phosphor::regular::CHECK_SQUARE,
                        "Task list",
                        BlockMenuAction::Prefix(BlockPrefix::Task),
                    ),
                    (
                        egui_phosphor::regular::QUOTES,
                        "Quote",
                        BlockMenuAction::Prefix(BlockPrefix::Quote),
                    ),
                ] {
                    if widgets::menu_item(ui, theme, Some(icon), label, None, true).clicked() {
                        chosen = Some(action);
                    }
                }
                widgets::menu_separator(ui, theme);
                if widgets::menu_item(
                    ui,
                    theme,
                    Some(egui_phosphor::regular::COPY),
                    "Duplicate",
                    None,
                    true,
                )
                .clicked()
                {
                    chosen = Some(BlockMenuAction::Duplicate);
                }
                if widgets::menu_item(
                    ui,
                    theme,
                    Some(egui_phosphor::regular::ARROW_UP),
                    "Move up",
                    None,
                    menu.top_block > 0,
                )
                .clicked()
                {
                    chosen = Some(BlockMenuAction::MoveUp);
                }
                if widgets::menu_item(
                    ui,
                    theme,
                    Some(egui_phosphor::regular::ARROW_DOWN),
                    "Move down",
                    None,
                    menu.top_block + 1 < block_count,
                )
                .clicked()
                {
                    chosen = Some(BlockMenuAction::MoveDown);
                }
                widgets::menu_separator(ui, theme);
                if widgets::menu_item(
                    ui,
                    theme,
                    Some(egui_phosphor::regular::TRASH),
                    "Delete",
                    None,
                    true,
                )
                .clicked()
                {
                    chosen = Some(BlockMenuAction::Delete);
                }
            });
        });
    (area.response.rect, chosen)
}
