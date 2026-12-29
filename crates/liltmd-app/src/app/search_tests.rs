use super::*;

fn large_document() -> OpenDoc {
    OpenDoc::new_untitled(&"needle ".repeat(60_000))
}

fn wait_for_search(app: &mut LiltMdApp, ctx: &egui::Context) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.search.searching {
        assert!(Instant::now() < deadline, "search worker timed out");
        app.poll_search(ctx);
        std::thread::yield_now();
    }
    app.poll_search(ctx);
}

#[test]
fn search_large_document_coalesces_to_latest_query() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(large_document());
    let doc_id = app.docs[0].doc.id;

    app.search.query = "needle".into();
    app.search.dirty = true;
    app.refresh_search_in(&ctx);
    assert!(app.search.searching);
    assert!(app.search.matches.is_empty());

    app.search.query = "absent".into();
    app.search.dirty = true;
    app.refresh_search_in(&ctx);
    wait_for_search(&mut app, &ctx);
    assert!(!app.search.searching);
    assert!(app.search.matches.is_empty());
    assert!(app.search.error.is_none());
    assert_eq!(app.search.last_doc, Some(doc_id));

    app.search.query = "needle".into();
    app.search.dirty = true;
    app.refresh_search_in(&ctx);
    wait_for_search(&mut app, &ctx);
    assert_eq!(app.search.matches.len(), 60_000);
    assert_eq!(app.search.last_rev, app.docs[0].doc.revision());
}

#[test]
fn search_large_document_options_replace_stale_results() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs
        .push(OpenDoc::new_untitled(&"Needle needle ".repeat(35_000)));

    app.search.query = "needle".into();
    app.search.dirty = true;
    app.refresh_search_in(&ctx);
    assert!(app.search.searching);

    app.search.query = "Needle".into();
    app.search.case_sensitive = true;
    app.search.dirty = true;
    app.refresh_search_in(&ctx);
    wait_for_search(&mut app, &ctx);
    assert_eq!(app.search.matches.len(), 35_000);
    assert_eq!(&"Needle needle "[app.search.matches[0].clone()], "Needle");

    app.search.whole_word = true;
    app.search.query = "needles".into();
    app.search.dirty = true;
    app.refresh_search_in(&ctx);
    wait_for_search(&mut app, &ctx);
    assert!(app.search.matches.is_empty());
    assert!(app.search.error.is_none());
}

#[test]
fn search_large_document_stale_results_do_not_survive_tab_or_close() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(large_document());
    app.docs.push(OpenDoc::new_untitled("needle needle"));
    let large_id = app.docs[0].doc.id;
    let small_id = app.docs[1].doc.id;

    app.search.query = "needle".into();
    app.search.dirty = true;
    app.refresh_search_in(&ctx);
    assert!(app.search.searching);

    app.switch_doc(1);
    app.refresh_search_in(&ctx);
    assert!(!app.search.searching);
    assert_eq!(app.search.matches.len(), 2);
    assert_eq!(app.search.last_doc, Some(small_id));
    std::thread::sleep(Duration::from_millis(20));
    app.poll_search(&ctx);
    assert_eq!(app.search.matches.len(), 2);
    assert_eq!(app.search.last_doc, Some(small_id));

    app.switch_doc(0);
    app.refresh_search_in(&ctx);
    assert!(app.search.searching);
    assert!(app.search.matches.is_empty());
    app.remove_doc(0);
    assert!(!app.search.searching);
    assert!(app.search.matches.is_empty());
    assert_ne!(app.search.last_doc, Some(large_id));
    app.poll_search(&ctx);
    assert!(app.search.matches.is_empty());
    assert!(!app.search.searching);
}

#[test]
fn search_large_document_replace_uses_current_query_and_undoes() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(large_document());
    let original = app.docs[0].doc.text();

    app.search.query = "needle".into();
    app.search.replacement = "X".into();
    app.search.dirty = true;
    app.refresh_search();
    assert!(app.search.searching);
    assert!(app.search.matches.is_empty());

    app.replace_current();
    assert!(app.docs[0].doc.text().starts_with("X needle "));
    assert!(app.search.searching);

    app.search.query = "missing".into();
    app.search.replacement = "Y".into();
    app.replace_current();
    assert!(app.docs[0].doc.text().starts_with("X needle "));
    assert!(!app.search.searching);

    app.undo();
    assert_eq!(app.docs[0].doc.text(), original);
}

#[test]
fn pending_search_never_navigates_or_replaces_from_an_old_revision() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    let original = format!("old old {}", "x".repeat(SYNC_SEARCH_LIMIT));
    app.docs.push(OpenDoc::new_untitled(&original));
    app.search.query = "old".into();
    app.refresh_search();
    wait_for_search(&mut app, &ctx);
    assert_eq!(app.search.matches.len(), 2);
    app.search.query = "new".into();
    app.refresh_search();
    assert!(app.search.searching);
    assert!(app.apply_tx(Transaction::replace("Edit", 0, 3, "new")));
    let cursor = app.docs[0].source.cursor;
    app.poll_search(&ctx);
    app.search_step(true);
    assert_eq!(app.docs[0].source.cursor, cursor);
    assert!(app.search.matches.is_empty());
    app.search.replacement = "now".into();
    app.replace_all();
    wait_for_search(&mut app, &ctx);
    assert_eq!(app.docs[0].doc.text(), original.replacen("old", "now", 1));
    assert!(app.search.matches.is_empty());
    app.undo();
    assert_eq!(app.docs[0].doc.text(), original.replacen("old", "new", 1));
}

#[test]
fn rapid_unicode_edits_and_replace_preserve_large_document_history() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    let body = "| name | value |\r\n| --- | --- |\r\n| caf\u{e9} | 17 |  \r\n\r\n".repeat(6000);
    let original = format!("# marker\r\n{body}marker  \r\n");
    app.docs.push(OpenDoc::new_untitled(&original));
    for i in 0..24 {
        app.search.query = format!("marker{i}");
        app.refresh_search();
        assert!(app.apply_tx(Transaction::replace("Insert", 0, 0, "\u{03bb}")));
    }
    let edited = format!("{}{original}", "\u{03bb}".repeat(24));
    app.search.query = "marker".into();
    app.search.replacement = "\u{96ea}".into();
    app.refresh_search();
    app.replace_all();
    let replaced = edited.replace("marker", "\u{96ea}");
    assert!(app.docs[0].doc.text() == replaced);
    app.undo();
    assert!(app.docs[0].doc.text() == edited);
    app.redo();
    assert!(app.docs[0].doc.text() == replaced);
    app.refresh_search();
    wait_for_search(&mut app, &ctx);
    assert!(app.search.matches.is_empty());
}

#[test]
fn search_invalid_regex_is_reported_immediately_for_small_documents() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let mut app = screenshot_app(&ctx, dir.path());
    app.docs.push(OpenDoc::new_untitled("alpha beta"));
    app.search.query = "(".into();
    app.search.regex = true;
    app.search.dirty = true;
    app.refresh_search();
    assert!(!app.search.searching);
    assert!(app.search.matches.is_empty());
    assert!(app.search.error.is_some());
}
