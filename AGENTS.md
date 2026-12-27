# Working in LiltMD

`crates/liltmd-app` builds the `liltmd` desktop editor. It depends on both
`liltmd-core` (document engine, no egui or eframe) and `liltmd-render`
(egui math and Mermaid painters). Neither library imports the app or the other library.

## Preserve the source

- `Document` owns the Markdown. Apply every change through `Document::apply(Transaction)`.
  Use parsed block, cell, or content ranges instead of serializing the whole document.
- Preserve untouched bytes, including front matter, CRLF, trailing spaces, HTML, and
  unsupported syntax. Show unsupported blocks as labelled raw cards editable in Source.
- Use UTF-8 byte offsets on character boundaries in the pre-edit document.
  Reject overlapping or out-of-bounds edits without applying any part of the transaction.
- For parser changes, check `comrak_options()` in `liltmd-core/src/markdown.rs`.
  Update shared rendering in `liltmd-app/src/rich.rs` and editor highlighting as needed.
- Implement targeted edits as pure functions in `liltmd-core/src/edit.rs` returning
  `Option<Transaction>`. Test `Transaction::apply_to_string` and undo and redo through `Document`.

## Change the app

- See [Architecture](docs/ARCHITECTURE.md) for view state, command handlers, and file recovery.
  New documents must accept typing without a click in Source and Visual.
- Use `theme.rs` tokens and `widgets.rs` controls instead of hard-coded colours or
  default egui visuals. Follow the [design guide](docs/DESIGN.md) for scaling and themes.
- Keep older settings readable with `#[serde(default)]` on `Config` and `TypographySettings`.
  Explain unsupported actions in the UI or docs instead of shipping dead controls.
- For new dependencies, record the purpose, licence, and rationale in
  [Dependencies](docs/DEPENDENCIES.md). Verify builds on Windows, macOS, and Linux.

## Keep the UI responsive

- Keep blocking work off the UI thread. Use a worker and channel as in `doc.rs`.
  Above `SYNC_PARSE_LIMIT`, coalesce parse requests and discard results for stale revisions.
- Invalidate stale cache entries by revision, not elapsed time. Render only visible
  blocks plus overscan and estimate offscreen heights. Request repaints only while
  work or animation is pending.
- For performance changes, use the [release benchmarks](docs/PERFORMANCE.md).

## Build and verify

Run from the repository root. Keep Clippy clean without new blanket lint allowances.

```bash
cargo build --locked -p liltmd-app
cargo build --locked --release -p liltmd-app
cargo test --workspace --locked
cargo test --locked -p liltmd-core --test fidelity
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

- Test engine changes in `liltmd-core`. For parser changes, add a fixture under
  `crates/liltmd-core/tests/fixtures` and assertions in `tests/fidelity.rs`.
- Test renderer changes in `liltmd-render` and app logic in `liltmd-app`.
- For UI changes, capture and inspect light and dark screenshots using the
  [testing guide](docs/TESTING.md). Automation must neither restore drafts nor save preferences.
  Set `LILTMD_DATA_DIR` to a disposable directory for manual tests.
- Record defects and their fixes in the [retrospective](docs/RETRO.md), not here.
