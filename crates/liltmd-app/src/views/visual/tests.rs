use eframe::egui;

use super::edit_state::{
    apply_tx, byte_to_char, char_to_byte, find_leaf_in_block_by_start, inject_synthetic_leaf,
    inline_edit_at_offset, leaf_editable_content, mapped_click_byte, synthetic_inline_edit,
    try_rebind_inline_edit, tx_for_buffer_diff,
};
use super::editor::{apply_structural_enter, handle_inline_enter};
use super::slash::{apply_slash_action, filtered_commands, slash_query_removal_range, SlashAction};
use crate::doc::{OpenDoc, ParseService};
use crate::sync::SyncState;
use liltmd_core::markdown::BlockKind;
use liltmd_core::BlockPrefix;

fn open(text: &str) -> (OpenDoc, ParseService) {
    let mut doc = OpenDoc::new_untitled(text);
    let svc = ParseService::start();
    doc.refresh_parse(&svc);
    (doc, svc)
}

#[test]
#[ignore = "release timing; generate scripts/bench-data with scripts/gen_bench_docs.py first"]
fn bench_active_code_typing() {
    use crate::theme::{ResolvedTheme, Theme, TypographySettings};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../scripts/bench-data/bench-code.md");
    let text = std::fs::read_to_string(path).unwrap();
    assert_eq!(text.matches("let item_").count(), 2000);
    let theme = Theme::new(ResolvedTheme::Light);
    let typo = TypographySettings::default();
    for item in [3, 1995] {
        let (mut doc, svc) = open(&text);
        let mut sync = SyncState::default();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut expected = text.clone();
        let mut at = text.find(&format!("item_{item} =")).unwrap();
        let (top, block) = doc
            .parsed
            .blocks
            .iter()
            .enumerate()
            .find(|(_, b)| matches!(&b.kind, BlockKind::CodeBlock(cb) if cb.content.contains(&at)))
            .unwrap();
        let start = text.find("fn compute").unwrap();
        let mut caret = text[start..at].chars().count();
        super::edit_state::start_code_edit(
            &mut doc.visual.view.code_edit,
            top,
            block,
            &text,
            doc.doc.revision(),
            Some(caret),
        );
        let id = egui::Id::new(("liltmd-code-edit", start));
        let mut samples = Vec::new();
        for frame in 0..60 {
            let mut input = egui::RawInput {
                time: Some(frame as f64 / 60.0),
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1050.0, 700.0),
                )),
                ..Default::default()
            };
            if frame == 1 || frame >= 20 {
                input.events.push(egui::Event::Text("x".into()));
                expected.insert(at, 'x');
                at += 1;
                caret += 1;
            }
            let now = std::time::Instant::now();
            let mut output = ctx.run_ui(input, |ui| {
                super::view::show(ui, &theme, &typo, &mut doc, &mut sync, &svc, true, false);
            });
            let elapsed = now.elapsed().as_micros();
            output.textures_delta.clear();
            assert!(doc.doc.text() == expected, "item {item}, frame {frame}");
            assert!(ctx.memory(|m| m.has_focus(id)));
            let range = egui::TextEdit::load_state(&ctx, id)
                .unwrap()
                .cursor
                .char_range()
                .unwrap();
            assert!(range.is_empty());
            assert_eq!(range.primary.index, egui::text::CCursor::new(caret).index);
            if frame >= 20 {
                assert!(
                    output.shapes.iter().any(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text().starts_with("fn compute") => {
                            let rect = t
                                .galley
                                .pos_from_cursor(range.primary)
                                .translate(t.pos.to_vec2());
                            s.clip_rect.contains(rect.center())
                        }
                        _ => false,
                    }),
                    "offscreen caret at item {item}, frame {frame}"
                );
                samples.push(elapsed);
            }
        }
        println!("typing item={item} us={samples:?}");
    }
}

#[test]
fn active_code_edit_limits_layout_and_propagates_comments() {
    use super::editor::LAYOUT_BYTES;
    use crate::theme::{ResolvedTheme, Theme, TypographySettings};
    let text = format!("```rust\nfn old() {{}}\n{}```", "let x = 1;\n".repeat(2000));
    let (mut doc, svc) = open(&text);
    super::edit_state::start_code_edit(
        &mut doc.visual.view.code_edit,
        0,
        &doc.parsed.blocks[0],
        &text,
        doc.doc.revision(),
        Some(3),
    );
    let ctx = egui::Context::default();
    crate::fonts::install(&ctx);
    let mut sync = SyncState::default();
    let mut frame = |doc: &mut OpenDoc, events, mode| {
        let theme = Theme::new(mode);
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(900., 700.),
            )),
            ..Default::default()
        };
        LAYOUT_BYTES.set(0);
        let mut out = ctx.run_ui(input, |ui| {
            super::view::show(
                ui,
                &theme,
                &TypographySettings::default(),
                doc,
                &mut sync,
                &svc,
                true,
                false,
            )
        });
        out.textures_delta.clear();
        let galley = out
            .shapes
            .into_iter()
            .find_map(|s| match s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with("fn ") => Some(t.galley),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            galley.text(),
            doc.visual.view.code_edit.as_ref().unwrap().buffer
        );
        galley.rows[18].visuals.mesh.vertices[0].color
    };
    let light = ResolvedTheme::Light;
    let before = frame(&mut doc, vec![], light);
    assert!(LAYOUT_BYTES.get() > 20_000);
    assert_eq!(
        frame(&mut doc, vec![egui::Event::Text("new_".into())], light),
        before
    );
    let bytes = LAYOUT_BYTES.get();
    assert!(
        (1..1024).contains(&bytes),
        "submitted {bytes} bytes for a local edit"
    );
    assert_eq!(
        frame(&mut doc, vec![egui::Event::Text("/*".into())], light),
        Theme::new(light).syntax.comment
    );
    assert_eq!(
        frame(&mut doc, vec![], ResolvedTheme::Dark),
        Theme::new(ResolvedTheme::Dark).syntax.comment
    );
}

#[test]
fn active_code_and_math_replace_selection_without_changing_surrounding_bytes() {
    use crate::theme::{ResolvedTheme, Theme, TypographySettings};
    use egui::{text::CCursor, text_selection::CCursorRange};
    for (fence, end, count) in [("```rust", "```", 101), ("```", "```", 0), ("$$", "$$", 0)] {
        let selected = "old\r\n\r\nβ";
        let text = format!(
            "{fence}\r\n{}café {selected} tail  \r\n{}{end}\r\n\r\nuntouched  \r\n",
            "a\r\n".repeat(7),
            "z\r\n".repeat(count)
        );
        let (mut doc, svc) = open(&text);
        super::edit_state::start_code_edit(
            &mut doc.visual.view.code_edit,
            0,
            &doc.parsed.blocks[0],
            &text,
            doc.doc.revision(),
            Some(0),
        );
        let edit = doc.visual.view.code_edit.as_ref().unwrap();
        let id = egui::Id::new(("liltmd-code-edit", edit.content.start));
        let at = edit.buffer[..edit.buffer.find(selected).unwrap()]
            .chars()
            .count();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let mut sync = SyncState::default();
        let mut frame = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    super::view::show(
                        ui,
                        &Theme::new(ResolvedTheme::Light),
                        &TypographySettings::default(),
                        &mut doc,
                        &mut sync,
                        &svc,
                        true,
                        false,
                    )
                },
            );
            out.textures_delta.clear();
            assert!(ctx.memory(|m| m.has_focus(id)));
            egui::TextEdit::load_state(&ctx, id).unwrap()
        };
        let mut state = frame(vec![]);
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(at),
            CCursor::new(at + selected.chars().count()),
        )));
        state.store(&ctx, id);
        let range = frame(vec![egui::Event::Text("λ".into())])
            .cursor
            .char_range()
            .unwrap();
        assert!(range.is_empty());
        assert_eq!(range.primary.index, CCursor::new(at + 1).index);
        let expected = text.replace(selected, "λ");
        assert_eq!(doc.doc.text(), expected);
        doc.doc.undo().unwrap();
        assert_eq!(doc.doc.text(), text);
        doc.doc.redo().unwrap();
        assert_eq!(doc.doc.text(), expected);
    }
}

#[test]
fn split_code_edit_reuses_preview_while_parse_is_pending() {
    use crate::theme::ResolvedTheme;
    for theme in [ResolvedTheme::Light, ResolvedTheme::Dark] {
        check_split_code_edit(crate::theme::Theme::new(theme));
    }
}

fn check_split_code_edit(theme: crate::theme::Theme) {
    use crate::rich::{SearchHighlights, CODE_JOBS};
    use crate::theme::TypographySettings;
    let text = format!(
        "```rust\nfn old() {{}}\n{}```\n\n{}",
        "let x = 1;\n".repeat(1999),
        "x".repeat(crate::doc::SYNC_PARSE_LIMIT)
    );
    let (mut doc, svc) = open(&text);
    super::edit_state::start_code_edit(
        &mut doc.visual.view.code_edit,
        0,
        &doc.parsed.blocks[0],
        &text,
        doc.doc.revision(),
        Some(3),
    );
    let ctx = egui::Context::default();
    crate::fonts::install(&ctx);
    let typo = TypographySettings::default();
    let mut sync = SyncState::default();
    let search = SearchHighlights::new(&[], 0, None, 0);
    let mut frame = |doc: &mut OpenDoc, events| {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            ui.columns(2, |panes| {
                super::view::show(
                    &mut panes[0],
                    &theme,
                    &typo,
                    doc,
                    &mut sync,
                    &svc,
                    true,
                    false,
                );
                crate::views::preview::show(
                    &mut panes[1],
                    &theme,
                    &typo,
                    doc,
                    &mut sync,
                    &svc,
                    &search,
                );
            });
        });
        output.textures_delta.clear();
        output
            .shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with("fn ") => {
                    Some(t.galley.text().lines().next().unwrap().to_owned())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    CODE_JOBS.set(0);
    assert_eq!(frame(&mut doc, vec![]), ["fn old() {}", "fn old() {}"]);
    assert!(CODE_JOBS.get() > 0);
    frame(&mut doc, vec![egui::Event::Text("new_".into())]);
    assert!(!doc.parsed_is_current());
    CODE_JOBS.set(0);
    for _ in 0..3 {
        assert_eq!(frame(&mut doc, vec![]), ["fn new_old() {}", "fn old() {}"]);
    }
    assert_eq!(
        CODE_JOBS.get(),
        0,
        "unchanged Preview rebuilt its code layout"
    );
    assert!(doc.accept_parse(svc.receive_parse()));
    assert_eq!(
        frame(&mut doc, vec![]),
        ["fn new_old() {}", "fn new_old() {}"]
    );
    frame(&mut doc, vec![egui::Event::Text("next_".into())]);
    assert_eq!(
        frame(&mut doc, vec![]),
        ["fn new_next_old() {}", "fn new_old() {}"]
    );
    assert_eq!(
        doc.doc.text(),
        text.replacen("fn old", "fn new_next_old", 1)
    );
}

#[test]
fn code_card_click_inserts_at_clicked_line_after_blank_and_crlf() {
    use crate::rich::{render_block, CodeCache, RenderCtx, RenderMode};
    use crate::theme::{ResolvedTheme, Theme, TypographySettings};
    let text = "```rust\r\ncafé\r\n\r\nabc\r\nlast\r\n```";
    let parsed = liltmd_core::parse_markdown(text);
    let ctx = egui::Context::default();
    crate::fonts::install(&ctx);
    let theme = Theme::new(ResolvedTheme::Light);
    let typo = TypographySettings::default();
    let mut cache = CodeCache::new();
    let mut code = None;
    let mut frame = |events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            ui.set_width(450.0);
            if let Some(edit) = &mut code {
                super::editor::render_code_editor(ui, &theme, &typo, edit, 450.0, &mut cache);
                return;
            }
            let mut rt = RenderCtx {
                selection: &mut Default::default(),
                theme: &theme,
                typo: &typo,
                mode: RenderMode::Visual,
                column_width: 450.0,
                code_cache: &mut cache,
                quote: false,
                show_markers: false,
            };
            let out = render_block(ui, &mut rt, text, &parsed.blocks[0]);
            super::editor::handle_leaf_clicks(
                ui, &theme, &typo, text, &parsed, 0, true, &out, &mut None, &mut code,
            );
        });
        output.textures_delta.clear();
        output.shapes
    };
    let pos = frame(vec![])
        .into_iter()
        .find_map(|s| match s.shape {
            egui::Shape::Text(t) if t.galley.text().contains("abc") => {
                Some(t.pos + t.galley.rows[2].rect().right_center().to_vec2())
            }
            _ => None,
        })
        .unwrap();
    for pressed in [true, false] {
        frame(vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]);
    }
    frame(vec![]);
    frame(vec![egui::Event::Text("!".into())]);
    assert_eq!(code.unwrap().buffer, "café\r\n\r\nabc!\r\nlast\r\n");
}

#[test]
fn slash_removal_range_is_char_safe() {
    assert_eq!(slash_query_removal_range("/heading 2", 0), (0, 10));
    assert_eq!(slash_query_removal_range("Hello\n/quo", 6), (6, 10));
    // A byte that is not a slash never removes anything.
    assert_eq!(slash_query_removal_range("Hello\n/quo", 7), (7, 7));
    // Multibyte text before the slash: "é" occupies bytes 0..2.
    assert_eq!(slash_query_removal_range("é/heading", 2), (2, 10));
    // Index inside a multibyte char floors to the char start; not a slash.
    assert_eq!(slash_query_removal_range("é/heading", 1), (0, 0));
    // Multibyte text inside the query.
    let s = "/héllo";
    assert_eq!(slash_query_removal_range(s, 0), (0, s.len()));
    assert_eq!(slash_query_removal_range("", 0), (0, 0));
    assert_eq!(slash_query_removal_range("abc", 99), (3, 3));
    assert_eq!(slash_query_removal_range(" /x", 1), (1, 3));
    // Slash only, then a newline.
    assert_eq!(slash_query_removal_range("/\nnext", 0), (0, 1));
}

#[test]
fn filtered_commands_handle_filters_and_unicode() {
    assert!(filtered_commands("").len() >= 15);
    let heading = filtered_commands("heading");
    assert!(heading.len() >= 4);
    assert_eq!(heading[0].label, "Heading 1");
    assert!(filtered_commands("zzzzqq").is_empty());
    assert!(filtered_commands("tábl").is_empty());
    assert!(filtered_commands("TABLE")
        .iter()
        .any(|c| c.label == "Table"));
    assert!(filtered_commands("  code  ")
        .iter()
        .any(|c| c.label == "Code block"));
    assert!(!filtered_commands("mermaid").is_empty());
}

#[test]
fn empty_doc_slash_commands_produce_expected_markdown() {
    let cases: Vec<(SlashAction, &str)> = vec![
        (SlashAction::Heading(Some(1)), "# "),
        (SlashAction::Heading(Some(2)), "## "),
        (SlashAction::Heading(Some(6)), "###### "),
        (SlashAction::Prefix(BlockPrefix::Paragraph), ""),
        (SlashAction::Prefix(BlockPrefix::Bullet), "- "),
        (SlashAction::Prefix(BlockPrefix::Ordered), "1. "),
        (SlashAction::Prefix(BlockPrefix::Task), "- [ ] "),
        (SlashAction::Prefix(BlockPrefix::Quote), "> "),
        (SlashAction::Snippet("```\n\n```\n"), "```\n\n```"),
        (SlashAction::Math, "$$\n\n$$"),
        (SlashAction::Image, "![Describe the image](image.png)"),
        (SlashAction::Link, "[link text](https://example.com)"),
        (SlashAction::Divider, "---"),
        (SlashAction::Footnote, "[^1]"),
    ];
    for (action, expected) in cases {
        let (mut doc, svc) = open("");
        let mut sync = SyncState::default();
        apply_slash_action(&mut doc, &svc, &mut sync, 0, action);
        assert_eq!(doc.doc.text(), expected, "expected {expected:?}");
        assert!(doc.parsed_is_current(), "expected fresh parse");
    }
    // Table and Mermaid produce parseable blocks.
    let (mut doc, svc) = open("");
    let mut sync = SyncState::default();
    apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Table);
    assert!(matches!(
        doc.parsed.blocks.first().map(|b| &b.kind),
        Some(BlockKind::Table(_))
    ));
    assert_eq!(doc.parsed.blocks[0].type_name(), "Table");
    let (mut doc, svc) = open("");
    apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Mermaid);
    let text = doc.doc.text();
    assert!(text.starts_with("```mermaid"));
    assert!(matches!(
        doc.parsed.blocks.first().map(|b| &b.kind),
        Some(BlockKind::CodeBlock(_))
    ));
    assert!(doc.parsed_is_current());
    // Paragraph action on an empty document is a no-op.
    let (mut doc, svc) = open("");
    apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Heading(None));
    assert_eq!(doc.doc.text(), "");
    assert!(doc.parsed_is_current());
}

#[test]
fn slash_conversions_reopen_the_inline_editor() {
    let (mut doc, svc) = open("Hello world");
    let mut sync = SyncState::default();
    apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Heading(Some(2)));
    assert_eq!(doc.doc.text(), "## Hello world");
    let edit = doc.visual.view.active_edit.as_ref().expect("reopened edit");
    assert_eq!(edit.top_block, 0);
    assert!(edit.focus_requested);
    assert_eq!(edit.buffer, "Hello world");
    assert_eq!(
        edit.content,
        doc.parsed.blocks[0].editable_content().unwrap()
    );

    let (mut doc, svc) = open("Hello world");
    apply_slash_action(
        &mut doc,
        &svc,
        &mut sync,
        0,
        SlashAction::Prefix(BlockPrefix::Task),
    );
    assert_eq!(doc.doc.text(), "- [ ] Hello world");
    assert!(doc.visual.view.active_edit.is_none());
    // Task list is not an inline-editable leaf.
}

#[test]
fn slash_snippets_replace_empty_paragraphs_and_append_after_text() {
    let (mut doc, svc) = open("Intro");
    let mut sync = SyncState::default();
    apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Divider);
    assert_eq!(doc.doc.text(), "Intro\n\n---");
    assert_eq!(doc.parsed.blocks.len(), 2);

    // A code block snippet opens the code editor on the new block.
    let (mut doc, svc) = open("");
    apply_slash_action(
        &mut doc,
        &svc,
        &mut sync,
        0,
        SlashAction::Snippet("```\n\n```\n"),
    );
    let edit = doc
        .visual
        .view
        .code_edit
        .as_ref()
        .expect("code editor opened");
    assert!(!edit.is_math);
    assert_eq!(edit.top_block, 0);

    let (mut doc, svc) = open("");
    apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Math);
    let edit = doc
        .visual
        .view
        .code_edit
        .as_ref()
        .expect("math editor opened");
    assert!(edit.is_math);
}

#[test]
fn slash_action_can_be_undone() {
    let (mut doc, svc) = open("Hello");
    let mut sync = SyncState::default();
    apply_slash_action(&mut doc, &svc, &mut sync, 0, SlashAction::Heading(Some(1)));
    assert_eq!(doc.doc.text(), "# Hello");
    doc.doc.undo().expect("undo");
    doc.refresh_parse(&svc);
    assert_eq!(doc.doc.text(), "Hello");
}

#[test]
fn apply_slash_action_tolerates_stale_block_indices() {
    let (mut doc, svc) = open("A\n\nB");
    let mut sync = SyncState::default();
    apply_slash_action(&mut doc, &svc, &mut sync, 99, SlashAction::Heading(Some(3)));
    assert_eq!(doc.doc.text(), "A\n\n### B");
    let (mut doc, svc) = open("");
    apply_slash_action(&mut doc, &svc, &mut sync, 42, SlashAction::Divider);
    assert_eq!(doc.doc.text(), "---");
}

#[test]
fn char_byte_helpers_round_trip_multibyte() {
    let s = "héllo 😀 wörld";
    let expected = [0, 1, 3, 4, 5, 6, 7, 11, 12, 13, 15, 16, 17, 18];
    for (i, &byte) in expected.iter().enumerate() {
        assert_eq!(char_to_byte(s, i), byte, "char {i}");
        assert!(s.is_char_boundary(byte), "byte {byte}");
        assert_eq!(byte_to_char(s, byte), i, "byte {byte}");
        if let Some(&next) = expected.get(i + 1) {
            assert_eq!(s[byte..next].chars().count(), 1, "char {i}");
        }
    }
    assert_eq!(char_to_byte(s, 9999), s.len());
    assert_eq!(byte_to_char(s, 9999), s.chars().count());
}

#[test]
fn structural_enter_splits_paragraph_and_focuses_new_block() {
    let (mut doc, svc) = open("Hello world\n\nNext\n");
    let content = doc.parsed.blocks[0].editable_content().unwrap();
    let edit = apply_structural_enter(&mut doc, &svc, 0, &content, 5, None).expect("edit");
    assert_eq!(doc.doc.text(), "Hello\n\n world\n\nNext\n");
    assert!(!edit.synthetic_empty);
    assert_eq!(edit.base_rev, doc.doc.revision());
    assert_eq!(
        doc.parsed.blocks[edit.top_block]
            .editable_content()
            .unwrap(),
        edit.content
    );
    assert!(edit.focus_requested);
    assert!(edit.pending_cursor.is_some());
    doc.doc.undo().unwrap();
    doc.refresh_parse(&svc);
    assert_eq!(doc.doc.text(), "Hello world\n\nNext\n");
}

#[test]
fn structural_enter_end_creates_synthetic_slot_with_render_leaf() {
    let (mut doc, svc) = open("Hello\n\nNext\n");
    let content = doc.parsed.blocks[0].editable_content().unwrap();
    let mut edit =
        apply_structural_enter(&mut doc, &svc, 0, &content, content.end, None).expect("edit");
    assert!(edit.synthetic_empty);
    assert_eq!(doc.doc.text(), "Hello\n\n\n\nNext\n");
    let mut render_parsed = (*doc.parsed).clone();
    let original_len = render_parsed.blocks.len();
    inject_synthetic_leaf(&mut render_parsed, &mut edit);
    assert_eq!(render_parsed.blocks.len(), original_len + 1);
    let injected = render_parsed.blocks.get(edit.top_block).unwrap();
    assert_eq!(
        leaf_editable_content(injected).unwrap(),
        edit.content.start..edit.content.start
    );
}

#[test]
fn structural_enter_continues_and_exits_list_in_visual_target() {
    let (mut doc, svc) = open("- one\n- two\n");
    let content = find_leaf_in_block_by_start(&doc.parsed.blocks[0], 2)
        .and_then(leaf_editable_content)
        .unwrap();
    let mut edit =
        apply_structural_enter(&mut doc, &svc, 0, &content, content.end, None).expect("continue");
    assert_eq!(doc.doc.text(), "- one\n- \n- two\n");
    assert!(edit.synthetic_empty);
    assert_eq!(edit.top_block, 0);
    let mut render_parsed = (*doc.parsed).clone();
    inject_synthetic_leaf(&mut render_parsed, &mut edit);
    let BlockKind::List(list) = &render_parsed.blocks[0].kind else {
        panic!();
    };
    assert_eq!(list.items[1].children.len(), 1);
    assert_eq!(
        list.items[1].children[0].editable_content().unwrap(),
        edit.content
    );

    let exit_content = edit.content.clone();
    let exit = apply_structural_enter(&mut doc, &svc, 0, &exit_content, exit_content.start, None)
        .expect("exit");
    assert_eq!(doc.doc.text(), "- one\n\n\n\n- two\n");
    assert!(exit.synthetic_empty);
    assert_eq!(exit.content.start, 7);
}

#[test]
fn shift_enter_preserves_newline_style_in_inline_edit() {
    for (text, expected) in [
        ("alpha\nbeta", "alpha  \n\nbeta"),
        ("alpha\r\nbeta", "alpha  \r\n\r\nbeta"),
    ] {
        egui::__run_test_ui(|ui| {
            let (mut doc, svc) = open(text);
            let mut edit = inline_edit_at_offset(&doc, 5, false).expect("inline edit");
            edit.last_caret = 5;
            edit.pending_cursor = Some(5);
            let edit_id = egui::Id::new(("liltmd-visual-inline", edit.content.start));
            let mut view = std::mem::take(&mut doc.visual.view);
            view.active_edit = Some(edit);
            ui.ctx().memory_mut(|m| m.request_focus(edit_id));
            ui.ctx().input_mut(|i| {
                i.events.push(egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::SHIFT,
                });
            });
            handle_inline_enter(ui.ctx(), &mut doc, &svc, &mut view);
            let edit = view.active_edit.as_ref().expect("still editing");
            assert_eq!(edit.buffer, expected);
        });
    }
}

#[test]
fn typed_list_prefix_rebinds_active_inline_edit() {
    let (mut doc, svc) = open("");
    let mut edit = synthetic_inline_edit(&doc, 0);
    edit.buffer = "- First".to_string();
    edit.last_caret = edit.buffer.chars().count();
    let tx = tx_for_buffer_diff(
        &edit.original,
        &edit.buffer,
        edit.content.start,
        "Edit text",
    )
    .unwrap();
    assert!(apply_tx(&mut doc, &svc, tx));
    edit.original = edit.buffer.clone();
    edit.base_rev = doc.doc.revision();
    let text_now = doc.doc.text();
    assert!(try_rebind_inline_edit(&mut edit, &doc.parsed, &text_now, 0));
    assert!(!edit.synthetic_empty);
    assert_eq!(edit.top_block, 0);
    assert_eq!(edit.buffer, "First");
    assert_eq!(edit.original, "First");
    assert_eq!(text_now.get(edit.content.clone()), Some("First"));
    assert_eq!(edit.pending_cursor, Some(5));
    let out = apply_structural_enter(
        &mut doc,
        &svc,
        edit.top_block,
        &edit.content,
        edit.content.end,
        None,
    )
    .expect("continue");
    assert_eq!(doc.doc.text(), "- First\n- ");
    assert!(out.synthetic_empty);

    let (mut doc, svc) = open("");
    let mut edit = synthetic_inline_edit(&doc, 0);
    edit.buffer = "- ".to_string();
    edit.last_caret = 2;
    let tx = tx_for_buffer_diff(
        &edit.original,
        &edit.buffer,
        edit.content.start,
        "Edit text",
    )
    .unwrap();
    assert!(apply_tx(&mut doc, &svc, tx));
    edit.original = edit.buffer.clone();
    edit.base_rev = doc.doc.revision();
    let text_now = doc.doc.text();
    assert!(try_rebind_inline_edit(&mut edit, &doc.parsed, &text_now, 0));
    assert!(edit.synthetic_empty);
    assert_eq!(edit.top_block, 0);
    assert_eq!(edit.content, 2..2);
    assert_eq!(edit.buffer, "");
}

#[test]
fn structural_enter_selection_is_one_utf8_safe_transaction() {
    let (mut doc, svc) = open("Héllo wörld αβγ\n");
    let content = doc.parsed.blocks[0].editable_content().unwrap();
    let text = doc.doc.text();
    let rel_start = text.find("wörld").unwrap();
    let rel_end = rel_start + "wörld".len();
    let selection = content.start + rel_start..content.start + rel_end;
    let edit = apply_structural_enter(
        &mut doc,
        &svc,
        0,
        &content,
        selection.start,
        Some(selection),
    )
    .expect("selection split");
    assert_eq!(doc.doc.text(), "Héllo \n\n αβγ\n");
    assert!(!edit.synthetic_empty);
    assert_eq!(edit.buffer.trim(), "αβγ");
    assert_eq!(edit.base_rev, doc.doc.revision());
    doc.doc.undo().unwrap();
    doc.refresh_parse(&svc);
    assert_eq!(doc.doc.text(), "Héllo wörld αβγ\n");
    doc.doc.redo().unwrap();
    doc.refresh_parse(&svc);
    assert_eq!(doc.doc.text(), "Héllo \n\n αβγ\n");
}

#[test]
fn click_mapping_past_last_glyph_is_content_end() {
    let map = [2..3, 3..4, 4..5, 5..6];
    assert_eq!(mapped_click_byte(&map, 0, 8), 2);
    assert_eq!(mapped_click_byte(&map, 3, 8), 5);
    assert_eq!(mapped_click_byte(&map, 4, 8), 8);
    assert_eq!(mapped_click_byte(&[], 0, 0), 0);
}

#[test]
fn tx_for_diff_offsets_are_applied_to_document() {
    let (mut doc, svc) = open("héllo");
    let original = doc.doc.text();
    let content = doc.parsed.blocks[0].editable_content().unwrap();
    let new_buffer = "héllo wörld";
    let tx = tx_for_buffer_diff(
        &original[content.clone()],
        new_buffer,
        content.start,
        "Edit text",
    )
    .unwrap();
    assert!(apply_tx(&mut doc, &svc, tx));
    assert_eq!(doc.doc.text(), "héllo wörld");
}
