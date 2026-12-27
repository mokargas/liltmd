# AGENTS.md: Working in the LiltMD repository

LiltMD is a Rust workspace (`cargo`) with three crates. This file tells automated
agents and contributors how the code is organised, how to build and verify
changes, and which rules are non-negotiable.

## Workspace at a glance

| Crate | Path | Depends on egui? | Responsibility |
| --- | --- | --- | --- |
| `liltmd-core` | `crates/liltmd-core` | **No** | Rope-backed `Document`, validated `Transaction`s, undo/redo, comrak block model with exact byte ranges, pulldown-cmark inline spans, targeted edit operations, search/replace, syntect highlighting, atomic file IO, recovery store, stats. |
| `liltmd-render` | `crates/liltmd-render` | Yes (`egui` only) | Native painter-based LaTeX math (`math.rs`) and Mermaid diagram (`mermaid.rs`) renderers. |
| `liltmd-app` | `crates/liltmd-app` | Yes (`eframe`/`wgpu`) | Binary `liltmd`: design system, dockable workspace, document tabs, Source / Visual / Preview views, outline, find, settings, automation. |

Dependency direction is strictly `liltmd-app → liltmd-core` and
`liltmd-app → liltmd-render`; the render crate never imports core or app logic.

## Non-negotiable invariants

1. **The document text is the single source of truth.** Views never own Markdown.
   Every change goes through `Document::apply(Transaction)` (or helpers in
   `liltmd_core::edit` / `liltmd_core::search` that return a `Transaction`).
2. **Preserve untouched Markdown byte-for-byte.** Never re-render or
   re-serialize a whole document to make an edit. Use targeted edits against
   the block/cell/content ranges from the parsed model. Front matter, CRLF,
   trailing spaces, unsupported syntax and HTML blocks must survive edits
   elsewhere untouched.
3. **Offsets are UTF-8 byte offsets** on character boundaries, in pre-edit
   coordinates for `Transaction.edits`. `Transaction::normalize` sorts and
   rejects out-of-bounds/overlapping edits; `Document::apply` additionally
   validates character boundaries against the rope and is atomic on error.
4. **The engine stays independent of egui.** No `egui`/`eframe` imports in
   `liltmd-core`. Anything that can be tested headlessly belongs there.
5. **Never silently drop unsupported syntax.** Unknown or unsupported blocks
   render as a labelled raw card and can be edited in Source.
6. **Design tokens only.** UI code reads colours/spacing from `theme.rs`
   (`Palette`, `SyntaxPalette`, `Metrics`, `TypographySettings`) and uses
   `widgets.rs` primitives. Do not hard-code hex colours or default egui
   widget visuals in views. Both themes must be checked.
7. **No new dependency without updating `docs/DEPENDENCIES.md`** (purpose,
   license, rationale) and verifying it builds on all three platforms.
8. **No placeholder functionality in shipped paths.** If something cannot be
   done, say so in UI/docs rather than leaving a dead control.

## Build, run and verify

Run from the repository root (Windows PowerShell or any shell):

```bash
cargo build -p liltmd-app                      # debug (deps optimised, see Cargo.toml)
cargo build --release -p liltmd-app            # release binary: target/release/liltmd(.exe)
cargo test --workspace                        # unit + fidelity + renderer tests
cargo test -p liltmd-core --test fidelity      # Markdown fixtures only
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

`cargo clippy ... -- -D warnings` must be clean. Crate-level `#![allow(deprecated)]`
and a few style allows live at the top of `crates/liltmd-app/src/main.rs` because
egui 0.38 deprecates APIs that are still functional; do not add new blanket
allows elsewhere.

### Running and visual QA

```powershell
# Real UI → PNG, exits automatically. Uses isolated defaults, never user config.
target\debug\liltmd.exe --screenshot out.png --theme dark --demo default --preset wysiwyg
target\debug\liltmd.exe --screenshot out.png --theme light --demo table_edit --preset default
target\debug\liltmd.exe --screenshot out.png --theme light --demo slash --preset default
target\debug\liltmd.exe --screenshot out.png --theme light --demo select --preset default
target\debug\liltmd.exe --screenshot out.png --theme light --demo typing --preset wysiwyg --type "Hello **world**"
# Benchmarks (release recommended): prints JSON and writes --bench-out
target\release\liltmd.exe --bench --open doc.md --preset reading --bench-out report.json
```

Demo names: `default`, `table`, `table_edit`, `math`, `slash`, `select`,
`typing`, `newdoc`, `mono`, `search`, `settings`, `shortcuts`, `about`, `quit`,
`focus`, `empty`, `long`. Presets: `default`, `source`, `split`, `wysiwyg`,
`writing`, `reading` (case-insensitive). Extra automation flags:
`--theme-family <id|custom:name>`, `--ui-scale <0.8-1.3>`,
`--chrome-density <0|1|2>`, `--click <x,y;x2,y2>` (scripted pointer
clicks, delivered as raw input so they behave like real clicks), `--click-frame <n>`,
`--keys <Enter,ArrowDown,Ctrl+Z,text:literal,…>` (one key per frame; env fallbacks
`LILTMD_TYPE` / `LILTMD_KEYS` avoid PowerShell quoting issues). When adding UI, capture both light and dark screenshots and
inspect them critically before claiming the work is done.

Set `LILTMD_DATA_DIR` to redirect config/recovery storage during manual testing.

## Where things live (`liltmd-app/src`)

| File | Contents |
| --- | --- |
| `main.rs` | CLI parsing (`--screenshot`, `--bench`, `--demo`, …), window/icon setup, `eframe::run_native`. |
| `app.rs` | `LiltMdApp` state, document lifecycle, transactions, presets, search commands, shortcuts, background polling (parse results, external changes, recovery snapshots, debounced config save). |
| `app_ui.rs` | `eframe::App::ui` composition: tab bar + app menu, toolbar, sidebar (outline / find), dock area, banners, status bar, toasts, modals, recovery prompt, automation frame loop. |
| `config.rs` | `Config` (theme mode + theme family, typography incl. typeface, interface scale and density, toolbar groups/position, window, presets, recent files), persisted atomically. |
| `theme.rs` | `ThemeMode`, `ResolvedTheme`, `Palette` (light/dark), `SyntaxPalette`, `Metrics` (scaled), `DocFont`, `TypographySettings`, `Theme::apply_global`, chrome density factor. |
| `themes.rs` | Theme sets (LiltMD, Solarized, Gruvbox, Nord, Catppuccin, Tokyo Night, GitHub), `ThemeSpec` → palette derivation, custom theme JSON files in `<data dir>/themes/`, preview swatches. |
| `fonts.rs` | Bundled font registration (Fira Sans, Spectral, IBM Plex Mono, Phosphor icons), named families, interface scale (`set_ui_scale`/`ui_scale`/`fs`). |
| `widgets.rs` | Bespoke controls: icon/toolbar/text buttons, chips, segmented control, stepper, switch, input field, menu item, kbd, separators, brand mark. |
| `workspace.rs` | `Pane` enum, built-in presets (`build_preset`), `egui_dock` styling, pane open/close/focus helpers. |
| `doc.rs` | `OpenDoc` (document + parse cache + per-view state + external state), `SourceState` (incl. code/style/galley caches), `PreviewState`, `VisualState`, `ParseService` background parse worker, `SnapshotService` background recovery writer, save/reload/snapshot logic. |
| `rich.rs` | Shared native block renderer (typography, inline runs, code cards, tables, quotes, lists, front matter, math/Mermaid cards, height estimation). |
| `sync.rs` | `SyncState` synchronized-scroll controller (anchor byte, driver, pending/following per view). |
| `commands.rs` | Editing commands (headings, block prefixes, inline formatting, snippets, footnote), demo document setup. |
| `settings_ui.rs` | Settings, shortcuts and about windows. |
| `views/source.rs` | Source editor: per-block Markdown highlight job with per-block style cache and galley cache, `TextEdit`, gutter, cursor/selection → transaction, scroll reporting. |
| `views/visual.rs` | Visual editor: block click-to-edit, `InlineEditorHook`, code/math editors, slash menu, floating toolbar, block handles/drag, block menu, table integration, commit logic. |
| `views/table_ui.rs` | Editable table rendering: cell editors, keyboard navigation, contextual toolbar, row/column/alignment transactions. |
| `views/preview.rs` | Preview: virtualized block rendering with cached heights, standalone images, sync reporting. |
| `views/outline.rs` | Heading outline with indentation, active-heading tracking, click navigation. |
| `automation.rs` + automation parts of `app_ui.rs` | Scripted screenshots, typing injection and `--bench` driver/report. |

## Common change recipes

- **Add a Markdown construct or fix block parsing:** edit `liltmd-core/src/markdown.rs`, add unit tests there plus a fixture case in `crates/liltmd-core/tests/fixtures` and assertions in `tests/fidelity.rs`. Then render it in `rich.rs` (and in `views/source.rs` and `views/visual.rs`'s code editor if syntax styling applies).
- **Add a targeted edit operation:** add a pure function in `liltmd-core/src/edit.rs` returning `Option<Transaction>`; unit test it with `Transaction::apply_to_string` and undo/redo through `Document`. Wire it to UI commands in `views/visual.rs` / `commands.rs`.
- **Add a toolbar/menu action:** add to `app_ui.rs` (`show_toolbar` / `show_app_menu`) and register a shortcut in `app.rs::handle_shortcuts`. Keep `ToolbarGroups` in `config.rs` in mind.
- **Add a slash command:** add a `SlashCommand` in `views/visual.rs::slash_commands` and handle its `SlashAction` in `apply_slash_action`.
- **Add a design token:** add the field to `Palette` in `theme.rs` with both `light()` and `dark()` values and derive it in `themes.rs::palette_from_spec`; never inline colours. Text/icon sizes in chrome go through `fonts::fs(base)`; control sizes/height/padding use `theme.unit()` or `theme.control_height()` so Interface scale and density keep working.
- **Background work:** use a channel + worker (see `ParseService` in `doc.rs`). Never block the UI thread; drop stale results by revision.
- **Config field:** add with `#[serde(default)]` on `Config`/`TypographySettings` so older config files still load.
- **Add a theme set:** add a `ThemeSpec` pair in `themes.rs::builtin_spec` and a `ThemeFamily` entry in `BUILTIN_FAMILIES`; settings and `--theme-family` pick it up automatically. Custom themes need no code: JSON files in `<data dir>/themes/` (also auto-created at startup).
- **Scale the interface:** helper `fonts::fs` for text, `theme.unit()` for boxes/padding; panel heights come from `theme.{toolbar,tab,status}_height()` and control height from `theme.control_height()`.

## Threading and performance rules

- UI thread must not block: large documents (> `SYNC_PARSE_LIMIT`, 400 KB) are parsed on the `liltmd-parse` worker; results are applied only if `revision` is current.
- Cache by revision, not by time: `SourceState::code_cache`, `PreviewState::height_cache`, per-view `text`/`positions`. Clear caches on revision changes.
- Virtualize long lists of blocks: render only blocks within the viewport ± overscan and estimate the rest (`rich::estimate_block_height`).
- Background parsing requests are coalesced; the worker drops stale revisions.
- Request repaints only while work is pending or animating; the UI is otherwise event-driven.

## Testing rules

- Every engine change needs tests in `liltmd-core`. Fidelity tests use real Markdown fixtures under `crates/liltmd-core/tests/fixtures`.
- Renderer changes need tests in `liltmd-render` (`egui::__run_test_ui` is used for smoke tests).
- App tests cover pure logic (config round-trip, sync state machine, edit commands returning transactions); widget behaviour is validated with automation screenshots.
- Record defects found and how they were resolved in `docs/RETRO.md`.

## Gotchas learned the hard way

- egui 0.38 uses `egui::Panel::top/bottom/left/right` (not `TopBottomPanel`/`SidePanel`), `ctx.all_styles_mut`/`set_visuals_of` (there is no `ctx.style_mut`), `ColorImage::size()` is deprecated in favour of `resolution()`, `ScrollArea` state exposes `clamped_offset()`/`unclamped_offset()` rather than a public `offset` field, and `Id::new` is deprecated in favour of `Id::unique`/`IdSalt::new` (the crate allows the warning).
- The scrollbar handle uses `widgets.inactive.bg_fill`, so that token is set to the translucent scrollbar colour, not the panel colour.
- `egui_dock` fills each tab to the full leaf width when `fill_tab_bar = true`; it is disabled so pane tabs stay compact.
- `TextEdit` ignores cursor/selection state while unfocused. The visual inline editor keeps its pending caret/selection until the editor reports focus (otherwise selections collapse on the first frame).
- `Margin` fields are `i8` in 0.38, so pixel values must be cast.
- `comrak` enabled `table`, `tasklist`, `strikethrough`, `autolink`, `footnotes`, `math_dollars`, `math_dollars_block`, `front_matter_delimiter`, `leave_footnote_definitions` and `leave_link_reference_definitions`.
- `comrak` ATX heading `sourcepos` columns for non-ASCII lines are unreliable; heading content ranges are recomputed from the source line in `markdown.rs`.
- The source editor's highlighter styles per top-level block (local run lists); the earlier whole-document run-splitting algorithm was O(blocks × runs) and made the Source preset unusable on 4,000-line files.
- Legacy configs may still contain `serif_body: true/false`; `TypographySettings` ignores unknown fields and uses `doc_font` (Serif/Sans/Mono) instead.
- A new document must be focusable in every view: `new_document` opens a synthetic empty inline edit in the Visual view and sets `SourceState::focus_requested` for the Source editor. Text in chrome is sized with `fonts::fs`; raw `FontId::new(13.0, …)` in a view will not follow the Interface scale.
- `liltmd-app` uses `windows_subsystem = "windows"` in release; `--bench` output is still visible when stdout is redirected.
- Automation runs must not open recovered snapshots or persist preferences; `LiltMdApp::new` guards this with `is_automation`.
