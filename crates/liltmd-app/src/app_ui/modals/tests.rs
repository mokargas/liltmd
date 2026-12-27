use super::*;
use crate::app::{painted_text, screenshot_app};

fn frame(app: &mut LiltMdApp, ctx: &egui::Context, events: Vec<egui::Event>) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(680., 460.))),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |_| {
        app.handle_shortcuts(ctx);
        app.show_modals(ctx);
    });
    out.textures_delta.clear();
    out
}

fn key(app: &mut LiltMdApp, ctx: &egui::Context, token: &str) {
    let mut input = egui::RawInput::default();
    super::super::automation::inject_key_token(&mut input, token);
    frame(app, ctx, input.events);
    frame(app, ctx, vec![]);
}

fn click(app: &mut LiltMdApp, ctx: &egui::Context, label: &str) {
    for _ in 0..3 {
        frame(app, ctx, vec![]);
    }
    let out = frame(app, ctx, vec![]);
    let pos = painted_text(&out)
        .find(|t| t.galley.text() == label)
        .unwrap_or_else(|| panic!("missing {label}"))
        .visual_bounding_rect()
        .center();
    for pressed in [true, false] {
        frame(
            app,
            ctx,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
    }
}

#[test]
fn preset_name_survives_repaints_and_enter_saves_it() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.modal = Some(Modal::SavePreset {
        name: String::new(),
    });
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    key(&mut app, &ctx, "text:Res");
    key(&mut app, &ctx, "text:earch");
    key(&mut app, &ctx, "Enter");
    assert!(app.cfg.custom_presets.contains_key("Research"));
    assert!(app.modal.is_none());
}

#[test]
fn replacing_a_preset_requires_explicit_confirmation() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.save_current_preset("Notes");
    let old = app.cfg.custom_presets["Notes"].clone();
    app.dock = workspace::build_preset("reading").0;
    app.modal = Some(Modal::SavePreset {
        name: "Notes".into(),
    });
    click(&mut app, &ctx, "Save preset");
    assert_eq!(app.cfg.custom_presets["Notes"], old);
    click(&mut app, &ctx, "Replace preset");
    assert_ne!(app.cfg.custom_presets["Notes"], old);
}

#[test]
fn discard_all_can_be_cancelled_before_any_snapshot_is_deleted() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    for name in ["one", "two"] {
        let snap = liltmd_core::files::make_snapshot(
            name.into(),
            None,
            name.into(),
            "draft".into(),
            None,
            true,
        );
        app.recovery.write_snapshot(&snap).unwrap();
        app.recovery_prompts.push(snap);
    }
    click(&mut app, &ctx, "Discard all");
    key(&mut app, &ctx, "Escape");
    assert_eq!(app.recovery.list_snapshots().len(), 2);
    click(&mut app, &ctx, "Discard all");
    click(&mut app, &ctx, "Discard 2 drafts");
    assert!(app.recovery.list_snapshots().is_empty());
}

#[test]
fn save_all_failure_keeps_work_open_and_retry_resumes_quit() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    crate::commands::setup_demo(&mut app, "quit", &ctx);
    let path = dir.path().join("notes.md");
    std::fs::create_dir(&path).unwrap();
    app.active_doc_mut().unwrap().doc.path = Some(path.clone());
    click(&mut app, &ctx, "Save all");
    assert!(!app.allow_close && app.active_doc().unwrap().is_dirty());
    std::fs::remove_dir(&path).unwrap();
    click(&mut app, &ctx, "Retry");
    assert!(app.allow_close && path.is_file());
}

#[test]
fn retry_saves_and_closes_only_the_requested_tab() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.new_document();
    crate::commands::set_document_content(&mut app, "first draft");
    let index = app.active;
    let backup = app.docs[index].make_snapshot();
    app.recovery.write_snapshot(&backup).unwrap();
    let path = dir.path().join("first.md");
    std::fs::create_dir(&path).unwrap();
    app.docs[index].doc.path = Some(path.clone());
    app.new_document();
    let other = app.active_doc().unwrap().doc.id;
    app.request_close_doc(index);
    click(&mut app, &ctx, "Save");
    assert!(app.docs[index].is_dirty());
    assert_eq!(app.recovery.list_snapshots(), vec![backup]);
    std::fs::remove_dir(&path).unwrap();
    click(&mut app, &ctx, "Retry");
    assert_eq!(std::fs::read_to_string(path).unwrap(), "first draft");
    assert!(app.recovery.list_snapshots().is_empty());
    assert_eq!(app.active_doc().unwrap().doc.id, other);
    assert_eq!(app.docs.len(), index + 1);
    assert!(!app.allow_close);
}

#[test]
fn preset_rejects_blank_input_then_allows_tabbing_to_cancel() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.modal = Some(Modal::SavePreset {
        name: String::new(),
    });
    for _ in 0..3 {
        frame(&mut app, &ctx, vec![]);
    }
    key(&mut app, &ctx, "Enter");
    assert!(app.modal.is_some());
    key(&mut app, &ctx, "text:Notes");
    key(&mut app, &ctx, "Tab");
    key(&mut app, &ctx, "Tab");
    key(&mut app, &ctx, "Enter");
    assert!(app.cfg.custom_presets.is_empty());
    assert!(app.modal.is_none());
}

#[test]
fn discard_one_confirms_only_that_draft_and_restore_keeps_its_backup() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    for name in ["one", "two"] {
        let snap = liltmd_core::files::make_snapshot(
            name.into(),
            None,
            name.into(),
            "draft".into(),
            None,
            true,
        );
        app.recovery.write_snapshot(&snap).unwrap();
        app.recovery_prompts.push(snap);
    }
    click(&mut app, &ctx, "Discard");
    assert_eq!(app.recovery.list_snapshots().len(), 2);
    click(&mut app, &ctx, "Discard 1 draft");
    click(&mut app, &ctx, "Restore");
    assert_eq!(app.active_doc().unwrap().title, "two");
    assert!(app.active_doc().unwrap().is_dirty());
    let backups = app.recovery.list_snapshots();
    assert_eq!(backups.len(), 1);
    assert_eq!(backups[0].key, "two");
}

#[test]
fn closing_an_unedited_file_does_not_erase_a_deferred_draft() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    let path = dir.path().join("notes.md");
    std::fs::write(&path, "saved").unwrap();
    let snap = liltmd_core::files::make_snapshot(
        liltmd_core::files::recovery_key(Some(&path), 1),
        Some(path.clone()),
        "notes.md".into(),
        "draft".into(),
        None,
        true,
    );
    app.recovery.write_snapshot(&snap).unwrap();
    app.recovery_prompts.push(snap.clone());
    click(&mut app, &ctx, "Decide later");
    app.open_path(&path, true).unwrap();
    app.close_active_doc();
    assert_eq!(app.recovery.list_snapshots(), vec![snap]);
}
