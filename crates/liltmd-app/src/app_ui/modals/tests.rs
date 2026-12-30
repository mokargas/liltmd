use super::*;
use crate::app::{painted_text, screenshot_app, AfterSave};

fn doc_ids(app: &LiltMdApp) -> Vec<u64> {
    app.docs.iter().map(|doc| doc.doc.id).collect()
}

fn push_clean(app: &mut LiltMdApp) -> u64 {
    app.new_document();
    app.active_doc().unwrap().doc.id
}

fn push_dirty(app: &mut LiltMdApp, content: &str) -> u64 {
    app.new_document();
    crate::commands::set_document_content(app, content);
    app.active_doc().unwrap().doc.id
}

fn push_dirty_file(app: &mut LiltMdApp, path: &std::path::Path, content: &str) -> u64 {
    std::fs::write(path, "old").unwrap();
    app.open_path(path, true).unwrap();
    crate::commands::set_document_content(app, content);
    app.active_doc().unwrap().doc.id
}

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

#[test]
fn closing_clean_range_only_removes_targets_and_keeps_active_tab() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    push_clean(&mut app);
    push_clean(&mut app);
    let c = push_clean(&mut app);
    let d = push_clean(&mut app);
    app.switch_doc(2);
    app.request_close_docs(0..2);
    assert_eq!(doc_ids(&app), vec![c, d]);
    assert_eq!(app.active_doc().unwrap().doc.id, c);
    assert!(app.modal.is_none());
    assert!(!app.allow_close);
}

#[test]
fn closing_range_never_closes_a_non_target_as_indices_shift() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    push_clean(&mut app);
    let b = push_dirty(&mut app, "draft b");
    let c = push_clean(&mut app);
    let d = push_clean(&mut app);
    app.switch_doc(3);
    app.request_close_docs(0..3);
    assert!(matches!(app.modal, Some(Modal::ConfirmCloseDoc { .. })));
    assert_eq!(doc_ids(&app), vec![b, c, d]);
    click(&mut app, &ctx, "Discard");
    assert_eq!(doc_ids(&app), vec![d]);
    assert_eq!(app.active_doc().unwrap().doc.id, d);
    assert!(app.modal.is_none());
}

#[test]
fn closing_range_confirms_each_dirty_target_and_cancel_stops_remaining() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    let a = push_clean(&mut app);
    let b = push_dirty(&mut app, "one");
    let c = push_clean(&mut app);
    let d = push_dirty(&mut app, "three");
    app.switch_doc(0);
    app.request_close_docs(1..4);
    assert_eq!(doc_ids(&app), vec![a, b, c, d]);
    assert!(matches!(app.modal, Some(Modal::ConfirmCloseDoc { .. })));
    click(&mut app, &ctx, "Discard");
    assert_eq!(doc_ids(&app), vec![a, d]);
    assert!(app.docs[1].is_dirty());
    assert!(matches!(app.modal, Some(Modal::ConfirmCloseDoc { .. })));
    click(&mut app, &ctx, "Cancel");
    assert!(app.modal.is_none());
    assert_eq!(doc_ids(&app), vec![a, d]);
    assert_eq!(app.active_doc().unwrap().doc.id, a);
}

#[test]
fn escape_after_partial_close_cancels_remaining_targets() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    push_clean(&mut app);
    let b = push_dirty(&mut app, "draft b");
    let c = push_clean(&mut app);
    app.switch_doc(2);
    app.request_close_docs(0..3);
    assert_eq!(doc_ids(&app), vec![b, c]);
    assert!(matches!(app.modal, Some(Modal::ConfirmCloseDoc { .. })));
    key(&mut app, &ctx, "Escape");
    assert!(app.modal.is_none());
    assert_eq!(doc_ids(&app), vec![b, c]);
    assert!(app.docs[0].is_dirty());
}

#[test]
fn closing_range_saves_dirty_targets_and_continues() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    let a = push_clean(&mut app);
    let p1 = dir.path().join("one.md");
    push_dirty_file(&mut app, &p1, "one draft");
    let p2 = dir.path().join("two.md");
    let c = push_dirty_file(&mut app, &p2, "two draft");
    app.switch_doc(0);
    app.request_close_docs(1..3);
    click(&mut app, &ctx, "Save");
    assert_eq!(std::fs::read_to_string(&p1).unwrap(), "one draft");
    assert_eq!(doc_ids(&app), vec![a, c]);
    assert!(matches!(app.modal, Some(Modal::ConfirmCloseDoc { .. })));
    click(&mut app, &ctx, "Save");
    assert_eq!(std::fs::read_to_string(&p2).unwrap(), "two draft");
    assert_eq!(doc_ids(&app), vec![a]);
    assert!(app.modal.is_none());
    assert_eq!(app.active_doc().unwrap().doc.id, a);
}

#[test]
fn retrying_a_failed_save_continues_closing_the_range() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    push_clean(&mut app);
    let b = push_dirty(&mut app, "first draft");
    let bad = dir.path().join("bad.md");
    std::fs::create_dir(&bad).unwrap();
    app.docs[1].doc.path = Some(bad.clone());
    let p2 = dir.path().join("two.md");
    let c = push_dirty_file(&mut app, &p2, "two draft");
    app.switch_doc(0);
    app.request_close_docs(0..3);
    assert_eq!(doc_ids(&app), vec![b, c]);
    click(&mut app, &ctx, "Save");
    assert!(matches!(app.modal, Some(Modal::SaveFailed { .. })));
    assert_eq!(doc_ids(&app), vec![b, c]);
    assert!(app.docs[0].is_dirty());
    std::fs::remove_dir(&bad).unwrap();
    click(&mut app, &ctx, "Retry");
    assert_eq!(std::fs::read_to_string(&bad).unwrap(), "first draft");
    assert_eq!(doc_ids(&app), vec![c]);
    assert!(app.docs[0].is_dirty());
    assert!(matches!(app.modal, Some(Modal::ConfirmCloseDoc { .. })));
    click(&mut app, &ctx, "Discard");
    assert!(app.docs.is_empty());
    assert!(app.modal.is_none());
}

#[test]
fn cancelling_save_failure_keeps_remaining_targets_open() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    push_clean(&mut app);
    let b = push_dirty(&mut app, "first draft");
    let bad = dir.path().join("bad.md");
    std::fs::create_dir(&bad).unwrap();
    app.docs[1].doc.path = Some(bad);
    let c = push_clean(&mut app);
    app.switch_doc(0);
    app.request_close_docs(0..3);
    assert_eq!(doc_ids(&app), vec![b, c]);
    click(&mut app, &ctx, "Save");
    assert!(matches!(app.modal, Some(Modal::SaveFailed { .. })));
    click(&mut app, &ctx, "Cancel");
    assert!(app.modal.is_none());
    assert_eq!(doc_ids(&app), vec![b, c]);
    assert!(app.docs[0].is_dirty());
    assert!(!app.allow_close);
}

#[test]
fn cancelling_save_as_does_not_close_or_advance_the_range() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    let a = push_dirty(&mut app, "draft");
    let b = push_clean(&mut app);
    app.request_close_docs(0..2);
    assert!(matches!(app.modal, Some(Modal::ConfirmCloseDoc { .. })));
    assert_eq!(doc_ids(&app), vec![a, b]);
    assert_eq!(app.save_chosen_document(0, None, AfterSave::Close), None);
    assert!(matches!(app.modal, Some(Modal::ConfirmCloseDoc { .. })));
    assert_eq!(doc_ids(&app), vec![a, b]);
    assert!(app.docs[0].is_dirty());
}

#[test]
fn cancelling_save_as_from_save_failure_keeps_documents_open() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    push_clean(&mut app);
    let b = push_dirty(&mut app, "first draft");
    let bad = dir.path().join("bad.md");
    std::fs::create_dir(&bad).unwrap();
    app.docs[1].doc.path = Some(bad);
    let c = push_clean(&mut app);
    app.switch_doc(0);
    app.request_close_docs(0..3);
    click(&mut app, &ctx, "Save");
    assert!(matches!(app.modal, Some(Modal::SaveFailed { .. })));
    assert_eq!(app.save_chosen_document(0, None, AfterSave::Close), None);
    assert!(matches!(app.modal, Some(Modal::SaveFailed { .. })));
    assert_eq!(doc_ids(&app), vec![b, c]);
    assert!(app.docs[0].is_dirty());
}
