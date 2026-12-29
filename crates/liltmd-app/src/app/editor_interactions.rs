use super::*;
use egui::{pos2, vec2, Event, FullOutput, PointerButton, Pos2, Rect, Shape};

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }
}

fn key(key: egui::Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn block_handle_has_visible_keyboard_focus_and_moves() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.active_view = Some(Pane::Visual);
    app.docs.push(OpenDoc::new_untitled("one\n\ntwo\n"));
    frame(&ctx, &mut app, vec![]);
    // The paragraph itself can receive focus before its handle.
    assert!((0..4).any(|_| {
        frame(&ctx, &mut app, vec![key(Key::Tab, Modifiers::NONE)]);
        let focused = frame(&ctx, &mut app, vec![]);
        let visible = painted_text(&focused)
            .any(|t| t.galley.text() == egui_phosphor::regular::DOTS_SIX_VERTICAL);
        visible
    }));
    frame(&ctx, &mut app, vec![key(Key::ArrowDown, Modifiers::ALT)]);
    assert_eq!(app.docs[0].doc.text(), "two\n\none\n");
    frame(&ctx, &mut app, vec![key(Key::ArrowUp, Modifiers::ALT)]);
    assert_eq!(app.docs[0].doc.text(), "one\n\ntwo\n");
}

#[test]
fn block_handle_click_keeps_move_menu_open() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.active_view = Some(Pane::Visual);
    app.docs.push(OpenDoc::new_untitled("one\n\ntwo\n"));
    let out = frame(&ctx, &mut app, vec![]);
    let paragraph = painted_text(&out)
        .find(|t| t.galley.text() == "one")
        .unwrap()
        .visual_bounding_rect()
        .center();
    let hovered = frame(&ctx, &mut app, vec![Event::PointerMoved(paragraph)]);
    let start = painted_text(&hovered)
        .find(|t| t.galley.text() == egui_phosphor::regular::DOTS_SIX_VERTICAL)
        .expect("hovering the paragraph reveals its handle")
        .visual_bounding_rect()
        .center();
    frame(
        &ctx,
        &mut app,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    frame(&ctx, &mut app, vec![button(start, false)]);
    let menu = frame(&ctx, &mut app, vec![]);
    assert!(
        painted_text(&menu).any(|t| t.galley.text() == "Move down"),
        "{start:?}: {:?}",
        painted_text(&menu)
            .map(|t| t.galley.text())
            .collect::<Vec<_>>()
    );
}

fn frame(ctx: &egui::Context, app: &mut LiltMdApp, events: Vec<Event>) -> FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(240., 115.), vec2(320., 440.))),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| app.show_pane(ui, app.active_view.unwrap()));
    out.textures_delta.clear();
    out
}

#[test]
fn block_drag_cancel_or_outside_does_not_move() {
    for escape in [false, true] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.active_view = Some(Pane::Visual);
        let text = "one\n\ntwo\n\nthree\n";
        app.docs.push(OpenDoc::new_untitled(text));
        let out = frame(&ctx, &mut app, vec![]);
        let start = painted_text(&out)
            .find(|t| t.galley.text() == "one")
            .unwrap()
            .visual_bounding_rect()
            .left_center()
            - vec2(19., 0.);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        let end = pos2(if escape { 300. } else { 80. }, 300.);
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)]);
        assert!(app.docs[0].visual.view.drag.is_some());
        if escape {
            frame(&ctx, &mut app, vec![key(Key::Escape, Modifiers::NONE)]);
        }
        frame(&ctx, &mut app, vec![button(end, false)]);
        assert_eq!(app.docs[0].doc.text(), text);
        assert!(app.docs[0].visual.view.drag.is_none());
    }
}

#[test]
fn block_drag_matches_rendered_gap_and_undo() {
    for prefix in [String::new(), "earlier\n\n".repeat(60)] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.active_view = Some(Pane::Visual);
        let text = format!("{prefix}one\n\ntwo\n\nthree\n\nfour\n");
        app.docs.push(OpenDoc::new_untitled(&text));
        if !prefix.is_empty() {
            frame(&ctx, &mut app, vec![]);
            app.sync.navigate_to(prefix.len());
            frame(&ctx, &mut app, vec![]);
            frame(&ctx, &mut app, vec![]);
            assert!(app.docs[0].visual.view.last_offset > 900.);
        }
        let out = frame(&ctx, &mut app, vec![]);
        let block = |word| {
            painted_text(&out)
                .find(|t| t.galley.text() == word)
                .unwrap()
                .visual_bounding_rect()
        };
        let start = block("one").left_center() - vec2(19., 0.);
        let gap = pos2(
            block("two").left(),
            (block("two").bottom() + block("three").top()) / 2.,
        );
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        let held = frame(&ctx, &mut app, vec![Event::PointerMoved(gap)]);
        assert!(app.docs[0].visual.view.drag.is_some());
        let marker = held.shapes.iter().find_map(|s| match &s.shape {
            Shape::LineSegment { points, stroke } if stroke.color == app.theme.palette.accent => {
                Some(points[0])
            }
            _ => None,
        });
        frame(&ctx, &mut app, vec![button(gap, false)]);
        assert_eq!(
            app.docs[0].doc.text(),
            format!("{prefix}two\n\none\n\nthree\n\nfour\n"),
            "marker {marker:?}, gap {gap:?}"
        );
        assert!(
            marker.unwrap().distance(gap) < 3.,
            "marker {marker:?}, gap {gap:?}"
        );
        app.undo();
        assert_eq!(app.docs[0].doc.text(), text);
    }
}

fn tint(out: &FullOutput, app: &LiltMdApp) -> Option<Rect> {
    out.shapes.iter().find_map(|s| match &s.shape {
        Shape::Rect(r) if r.fill == crate::widgets::with_alpha(app.theme.palette.accent, 0x0C) => {
            Some(r.rect)
        }
        _ => None,
    })
}

#[test]
fn source_click_tints_only_the_wrapped_caret_row() {
    for (count, numbers) in [(12, true), (1250, true), (12, false), (1250, false)] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.active_view = Some(Pane::Source);
        app.cfg.typography.source_line_numbers = numbers;
        let text = format!(
            "{}{}\n{}",
            "line\n".repeat(6),
            "wrapped ".repeat(7),
            "other\n".repeat(count)
        );
        app.docs.push(OpenDoc::new_untitled(&text));
        let out = frame(&ctx, &mut app, vec![]);
        let src = painted_text(&out)
            .find(|t| t.galley.text().contains("wrapped"))
            .unwrap();
        let row = src.galley.rows[7].rect().translate(src.pos.to_vec2());
        let start = row.left_center() + vec2(2., 0.);
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        let clicked = frame(&ctx, &mut app, vec![button(start, false)]);
        let band = tint(&clicked, &app).unwrap();
        assert!(
            band.contains(start) && (band.height() - row.height()).abs() < 1.,
            "{count}: {band:?}, row {row:?}"
        );
    }
}

fn check_selection_sync(preset: &str, markdown: &str, from_preview: bool) {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.apply_preset(preset);
    app.docs.push(OpenDoc::new_untitled(markdown));
    app.sync.enabled = false;
    let focused = std::cell::Cell::new(true);
    let draw = |app: &mut LiltMdApp, events| {
        let input = egui::RawInput {
            focused: focused.get(),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1100., 600.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            app.handle_shortcuts(&ctx);
            app.show_central(ui);
        });
        output.textures_delta.clear();
        output
    };
    draw(&mut app, vec![]);
    let mut out = draw(&mut app, vec![]);
    let divider = if preset == "WYSIWYG" {
        1100. * 0.56
    } else {
        1100. * 0.5
    };
    if preset == "WYSIWYG" && !from_preview {
        let pos = painted_text(&out)
            .find(|t| t.pos.x < divider && t.galley.text().contains("café"))
            .unwrap()
            .visual_bounding_rect()
            .center();
        draw(&mut app, vec![Event::PointerMoved(pos), button(pos, true)]);
        draw(&mut app, vec![button(pos, false)]);
        draw(&mut app, vec![]);
        out = draw(&mut app, vec![]);
    }
    // Select the last occurrence, even if the two panes display different markup.
    let last_word = |text: &str| text.rsplit_once("café").unwrap().0.chars().count();
    let label = painted_text(&out)
        .find(|t| t.galley.text().contains("café") && (t.pos.x > divider) == from_preview)
        .unwrap();
    let first = last_word(label.galley.text());
    let at = |i| {
        label.pos
            + label
                .galley
                .pos_from_cursor(egui::text::CCursor::new(i))
                .center()
                .to_vec2()
    };
    let (start, end) = (at(first + 4), at(first));
    draw(
        &mut app,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    draw(&mut app, vec![Event::PointerMoved(end)]);
    draw(&mut app, vec![button(end, false)]);
    let out = draw(&mut app, vec![Event::Copy]);
    assert!(out
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(s) if s == "café")));
    let selected_color = app.theme.palette.selection_text;
    let selected = |out: &FullOutput| {
        let label = painted_text(out)
            .find(|t| t.galley.text().contains("café") && (t.pos.x > divider) != from_preview)
            .unwrap();
        let mut indices = Vec::new();
        let mut offset = 0;
        for row in &label.galley.rows {
            for (i, g) in row.glyphs.iter().enumerate() {
                if !g.chr.is_whitespace()
                    && row.visuals.mesh.vertices[g.first_vertex as usize].color == selected_color
                {
                    indices.push(offset + i);
                }
            }
            offset += row.glyphs.len() + usize::from(row.ends_with_newline);
        }
        (last_word(label.galley.text()), indices)
    };
    let (start, indices) = selected(&out);
    assert_eq!(
        indices,
        (start..start + 4).collect::<Vec<_>>(),
        "{markdown}, from preview: {from_preview}"
    );
    draw(&mut app, vec![key(Key::ArrowRight, Modifiers::SHIFT)]);
    let shortened = draw(&mut app, vec![Event::Copy]);
    assert!(shortened
        .platform_output
        .commands
        .iter()
        .any(|c| matches!(c, egui::OutputCommand::CopyText(s) if s == "afé")));
    assert_eq!(
        selected(&shortened).1,
        (start + 1..start + 4).collect::<Vec<_>>()
    );
    focused.set(false);
    assert_eq!(selected(&draw(&mut app, vec![])), selected(&shortened));
    focused.set(true);
    app.cfg.sync_selection = false;
    assert!(selected(&draw(&mut app, vec![])).1.is_empty());
    assert_eq!(app.docs[0].doc.text(), markdown);
}

#[test]
fn split_selection_sync_tracks_the_right_occurrence_in_both_directions() {
    let markdown = "café **[café](url)** end";
    for from_preview in [true, false] {
        check_selection_sync("Split", markdown, from_preview);
    }
}

#[test]
fn selection_sync_after_blank_code_lines() {
    for from_preview in [false, true] {
        for newline in ["\n", "\r\n"] {
            let markdown = ["```text", "a", "", "café café end", "```"].join(newline);
            check_selection_sync("Split", &markdown, from_preview);
        }
    }
}

#[test]
fn selection_sync_in_raw_html_with_crlf() {
    for from_preview in [false, true] {
        check_selection_sync("Split", "<div>\r\ncafé café end\r\n</div>", from_preview);
    }
}

#[test]
fn visual_selection_sync_in_both_directions() {
    for markdown in [
        "café café end",
        "```text\ncafé café end\n```",
        "| Name |\n| --- |\n| café café end |",
    ] {
        for from_preview in [true, false] {
            check_selection_sync("WYSIWYG", markdown, from_preview);
        }
    }
}

#[test]
fn source_drag_keeps_press_anchor_and_hides_caret_tint() {
    for count in [1250, 12] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.active_view = Some(Pane::Source);
        app.docs
            .push(OpenDoc::new_untitled(&"abcdef\n".repeat(count)));
        let out = frame(&ctx, &mut app, vec![]);
        let src = painted_text(&out)
            .find(|t| t.galley.text().contains("abcdef"))
            .unwrap();
        let at = |index| {
            src.pos
                + src
                    .galley
                    .pos_from_cursor(egui::text::CCursor::new(index))
                    .center()
                    .to_vec2()
        };
        let (start, end) = (at(1), at(5));
        frame(
            &ctx,
            &mut app,
            vec![Event::PointerMoved(start), button(start, true)],
        );
        frame(&ctx, &mut app, vec![Event::PointerMoved(end)]);
        frame(&ctx, &mut app, vec![button(end, false)]);
        let copied = frame(&ctx, &mut app, vec![Event::Copy]);
        assert!(
            copied
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == "bcde")),
            "{count}: {:?}",
            copied.platform_output.commands
        );
        assert!(tint(&copied, &app).is_none());
        frame(&ctx, &mut app, vec![key(Key::ArrowLeft, Modifiers::SHIFT)]);
        let shortened = frame(&ctx, &mut app, vec![Event::Copy]);
        assert!(
            shortened
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == "bcd")),
            "{count}: {:?}",
            shortened.platform_output.commands
        );
        assert!(tint(&shortened, &app).is_none());
    }
}
