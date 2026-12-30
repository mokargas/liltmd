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
fn preview_selection_actions_use_rendered_text_and_leave_markdown_untouched() {
    let markdown = "**café** and [tea](https://example.org)";
    for action in ["Copy", "Find", "Escape"] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.apply_preset("Reading");
        app.cfg.sync_selection = action != "Find";
        app.search.regex = true;
        app.docs.push(OpenDoc::new_untitled(markdown));
        let mut preview = |events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(500., 300.))),
                    events,
                    ..Default::default()
                },
                |ui| app.show_pane(ui, Pane::Preview),
            );
            out.textures_delta.clear();
            out
        };
        let start = pos2(45., 36.);
        let end = pos2(205., 36.);
        preview(vec![]);
        preview(vec![Event::PointerMoved(start), button(start, true)]);
        let dragging = preview(vec![Event::PointerMoved(end)]);
        assert!(!painted_text(&dragging).any(|t| t.galley.text() == "Copy"));
        preview(vec![button(end, false)]);
        preview(vec![]);
        let toolbar = preview(vec![]);
        let target = painted_text(&toolbar)
            .find(|t| t.galley.text() == if action == "Escape" { "Copy" } else { action })
            .expect("selection actions should appear after release")
            .visual_bounding_rect()
            .center();
        if action == "Escape" {
            preview(vec![key(Key::Escape, Modifiers::NONE)]);
            assert!(!painted_text(&preview(vec![])).any(|t| t.galley.text() == "Copy"));
        } else {
            preview(vec![Event::PointerMoved(target), button(target, true)]);
            let out = preview(vec![button(target, false)]);
            if action == "Copy" {
                assert!(out.platform_output.commands.iter().any(|cmd| {
                    matches!(cmd, egui::OutputCommand::CopyText(s) if s == "café and tea")
                }));
            } else {
                assert!(app.sidebar_visible && app.sidebar_tab == SidebarTab::Find);
                assert_eq!(app.search.query, "café and tea");
                assert!(!app.search.show_replace && !app.search.regex);
            }
        }
        assert_eq!(app.docs[0].doc.text(), markdown);
    }
}

fn preview_shape<'a>(output: &'a FullOutput, contains: &str) -> &'a egui::epaint::TextShape {
    painted_text(output)
        .find(|t| t.galley.text().contains(contains))
        .unwrap_or_else(|| panic!("missing preview text containing {contains:?}"))
}

fn preview_char_index(shape: &egui::epaint::TextShape, needle: &str) -> usize {
    let byte = shape
        .galley
        .text()
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} not in {:?}", shape.galley.text()));
    shape.galley.text()[..byte].chars().count()
}

fn preview_cursor(shape: &egui::epaint::TextShape, char_index: usize) -> Pos2 {
    shape.pos
        + shape
            .galley
            .pos_from_cursor(egui::text::CCursor::new(char_index))
            .center()
            .to_vec2()
}

fn preview_frame(
    ctx: &egui::Context,
    app: &mut LiltMdApp,
    time: &mut f64,
    events: Vec<Event>,
) -> FullOutput {
    *time += 1.0 / 60.0;
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(900., 640.))),
        time: Some(*time),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| {
        app.handle_shortcuts(ui.ctx());
        app.show_central(ui);
    });
    out.textures_delta.clear();
    out
}

fn preview_click(ctx: &egui::Context, app: &mut LiltMdApp, time: &mut f64, pos: Pos2) {
    preview_frame(ctx, app, time, vec![Event::PointerMoved(pos)]);
    preview_frame(ctx, app, time, vec![]);
    preview_frame(
        ctx,
        app,
        time,
        vec![Event::PointerMoved(pos), button(pos, true)],
    );
    preview_frame(ctx, app, time, vec![button(pos, false)]);
    preview_frame(ctx, app, time, vec![]);
}

fn preview_drag(
    ctx: &egui::Context,
    app: &mut LiltMdApp,
    time: &mut f64,
    start: Pos2,
    end: Pos2,
) -> FullOutput {
    preview_frame(ctx, app, time, vec![Event::PointerMoved(start)]);
    preview_frame(ctx, app, time, vec![]);
    preview_frame(
        ctx,
        app,
        time,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    for step in 1..=6 {
        let t = step as f32 / 6.0;
        let pos = start + (end - start) * t;
        preview_frame(ctx, app, time, vec![Event::PointerMoved(pos)]);
    }
    preview_frame(ctx, app, time, vec![]);
    preview_frame(ctx, app, time, vec![Event::PointerMoved(end)]);
    preview_frame(ctx, app, time, vec![]);
    preview_frame(ctx, app, time, vec![button(end, false)]);
    let mut out = preview_frame(ctx, app, time, vec![]);
    for _ in 0..4 {
        out = preview_frame(ctx, app, time, vec![]);
    }
    out
}

fn preview_toolbar_labels(output: &FullOutput) -> Vec<String> {
    painted_text(output)
        .map(|t| t.galley.text().to_string())
        .collect()
}

fn preview_click_toolbar(
    ctx: &egui::Context,
    app: &mut LiltMdApp,
    time: &mut f64,
    output: &FullOutput,
    label: &str,
) -> FullOutput {
    let pos = painted_text(output)
        .find(|t| t.galley.text() == label)
        .unwrap_or_else(|| panic!("missing {label:?} in {:?}", preview_toolbar_labels(output)))
        .visual_bounding_rect()
        .center();
    preview_frame(
        ctx,
        app,
        time,
        vec![Event::PointerMoved(pos), button(pos, true)],
    );
    preview_frame(ctx, app, time, vec![button(pos, false)])
}

#[test]
fn preview_multiword_drag_shows_actions_in_central_view() {
    let cases = [
        (
            "alpha beta gamma delta",
            "alpha",
            0usize,
            "beta",
            4usize,
            "alpha beta",
            "Copy",
            false,
        ),
        (
            "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega alpha beta gamma delta",
            "theta",
            0usize,
            "omega",
            5usize,
            "theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega",
            "Copy",
            true,
        ),
        (
            "alpha beta\n\nsecond paragraph words\n\nthird paragraph",
            "beta",
            0usize,
            "paragraph",
            9usize,
            "beta\n\nsecond paragraph",
            "Find",
            false,
        ),
    ];
    for (markdown, start_needle, start_offset, end_needle, end_offset, expected, action, wrapped) in
        cases
    {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut app = screenshot_app(&ctx, dir.path());
        app.apply_preset("Reading");
        app.docs.push(OpenDoc::new_untitled(markdown));
        let mut time = 0.0;
        preview_frame(&ctx, &mut app, &mut time, vec![]);
        let out = preview_frame(&ctx, &mut app, &mut time, vec![]);
        let start_shape = preview_shape(&out, start_needle).clone();
        let end_shape = preview_shape(&out, end_needle).clone();
        let start = preview_cursor(
            &start_shape,
            preview_char_index(&start_shape, start_needle) + start_offset,
        ) + vec2(1., 0.);
        let end = preview_cursor(
            &end_shape,
            preview_char_index(&end_shape, end_needle) + end_offset,
        ) - vec2(1., 0.);
        if wrapped {
            assert!(start_shape.galley.rows.len() > 1);
            assert!(end.y > start.y, "wrapped selection should span rows");
        }
        // Leave an egui label selection behind, as a earlier click or
        // single-word selection would. egui 0.38 must still report this drag.
        preview_click(
            &ctx,
            &mut app,
            &mut time,
            preview_cursor(
                &start_shape,
                preview_char_index(&start_shape, start_needle) + 1,
            ),
        );
        for _ in 0..25 {
            preview_frame(&ctx, &mut app, &mut time, vec![]);
        }
        let released = preview_drag(&ctx, &mut app, &mut time, start, end);
        let labels = preview_toolbar_labels(&released);
        assert!(
            labels.iter().any(|t| t == "Copy") && labels.iter().any(|t| t == "Find"),
            "{markdown:?}: missing selection actions in {labels:?}"
        );
        let keyboard = preview_frame(&ctx, &mut app, &mut time, vec![Event::Copy]);
        assert!(
            keyboard
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == expected)),
            "{markdown:?}: {:?}",
            keyboard.platform_output.commands
        );
        let action_out = preview_click_toolbar(&ctx, &mut app, &mut time, &released, action);
        if action == "Copy" {
            assert!(
                action_out
                    .platform_output
                    .commands
                    .iter()
                    .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == expected)),
                "{markdown:?}: {:?}",
                action_out.platform_output.commands
            );
        } else {
            assert!(app.sidebar_visible && app.sidebar_tab == SidebarTab::Find);
            assert_eq!(app.search.query, expected);
            assert!(!app.search.show_replace && !app.search.regex);
        }
        assert_eq!(app.docs[0].doc.text(), markdown);
    }
}

#[test]
fn preview_single_word_and_following_multiword_drag_both_show_actions() {
    let markdown = "alpha beta gamma delta epsilon zeta eta theta";
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.apply_preset("Reading");
    app.docs.push(OpenDoc::new_untitled(markdown));
    let mut time = 0.0;
    preview_frame(&ctx, &mut app, &mut time, vec![]);
    let out = preview_frame(&ctx, &mut app, &mut time, vec![]);
    let shape = preview_shape(&out, "alpha").clone();
    let index = |needle: &str| preview_char_index(&shape, needle);
    let beta = preview_cursor(&shape, index("beta") + 1);
    // Select one word with a realistic double-click.
    preview_frame(&ctx, &mut app, &mut time, vec![Event::PointerMoved(beta)]);
    preview_frame(&ctx, &mut app, &mut time, vec![]);
    preview_frame(
        &ctx,
        &mut app,
        &mut time,
        vec![Event::PointerMoved(beta), button(beta, true)],
    );
    preview_frame(&ctx, &mut app, &mut time, vec![button(beta, false)]);
    preview_frame(&ctx, &mut app, &mut time, vec![button(beta, true)]);
    preview_frame(&ctx, &mut app, &mut time, vec![button(beta, false)]);
    let mut word = preview_frame(&ctx, &mut app, &mut time, vec![]);
    for _ in 0..4 {
        word = preview_frame(&ctx, &mut app, &mut time, vec![]);
    }
    let labels = preview_toolbar_labels(&word);
    assert!(
        labels.iter().any(|t| t == "Copy") && labels.iter().any(|t| t == "Find"),
        "single word: {labels:?}"
    );
    let copied = preview_frame(&ctx, &mut app, &mut time, vec![Event::Copy]);
    assert!(copied
        .platform_output
        .commands
        .iter()
        .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == "beta")));
    // Pause beyond the double-click interval, then drag two words. The
    // single-word label selection is still registered with egui here.
    for _ in 0..30 {
        preview_frame(&ctx, &mut app, &mut time, vec![]);
    }
    let start = preview_cursor(&shape, index("gamma")) + vec2(1., 0.);
    let end = preview_cursor(&shape, index("delta") + 5) - vec2(1., 0.);
    let released = preview_drag(&ctx, &mut app, &mut time, start, end);
    let labels = preview_toolbar_labels(&released);
    assert!(
        labels.iter().any(|t| t == "Copy") && labels.iter().any(|t| t == "Find"),
        "multiword after single word: {labels:?}"
    );
    let copied = preview_click_toolbar(&ctx, &mut app, &mut time, &released, "Copy");
    assert!(copied
        .platform_output
        .commands
        .iter()
        .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == "gamma delta")));
    assert_eq!(app.docs[0].doc.text(), markdown);
}

#[test]
fn preview_drag_release_coalesced_with_last_move_still_shows_actions() {
    let markdown = "alpha beta gamma delta";
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.apply_preset("Reading");
    app.docs.push(OpenDoc::new_untitled(markdown));
    let mut time = 0.0;
    preview_frame(&ctx, &mut app, &mut time, vec![]);
    let out = preview_frame(&ctx, &mut app, &mut time, vec![]);
    let shape = preview_shape(&out, "alpha").clone();
    let start = preview_cursor(&shape, preview_char_index(&shape, "alpha")) + vec2(1., 0.);
    let end = preview_cursor(&shape, preview_char_index(&shape, "beta") + 4) - vec2(1., 0.);
    preview_click(&ctx, &mut app, &mut time, start);
    for _ in 0..25 {
        preview_frame(&ctx, &mut app, &mut time, vec![]);
    }
    preview_frame(&ctx, &mut app, &mut time, vec![Event::PointerMoved(start)]);
    preview_frame(&ctx, &mut app, &mut time, vec![]);
    preview_frame(
        &ctx,
        &mut app,
        &mut time,
        vec![Event::PointerMoved(start), button(start, true)],
    );
    // The last drag movement and the pointer release can arrive in one frame.
    preview_frame(
        &ctx,
        &mut app,
        &mut time,
        vec![Event::PointerMoved(end), button(end, false)],
    );
    assert!(
        ctx.has_requested_repaint(),
        "release must schedule the pass that shows the toolbar"
    );
    let mut released = preview_frame(&ctx, &mut app, &mut time, vec![]);
    for _ in 0..4 {
        released = preview_frame(&ctx, &mut app, &mut time, vec![]);
    }
    let labels = preview_toolbar_labels(&released);
    assert!(
        labels.iter().any(|t| t == "Copy") && labels.iter().any(|t| t == "Find"),
        "coalesced release: {labels:?}"
    );
    let copied = preview_click_toolbar(&ctx, &mut app, &mut time, &released, "Copy");
    assert!(copied
        .platform_output
        .commands
        .iter()
        .any(|cmd| matches!(cmd, egui::OutputCommand::CopyText(s) if s == "alpha beta")));
    assert_eq!(app.docs[0].doc.text(), markdown);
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
