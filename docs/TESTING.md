# Testing LiltMD

The Cargo suite runs headless. It checks the Markdown engine, renderers, and app behaviour. For visual checks, run the desktop binary and compare its output with the [reference screenshots](screenshots/). See [RETRO.md](RETRO.md) for past regressions.

## 1. Running the suite

```bash
cargo test --workspace --locked                 # all crates and fixtures
cargo test --workspace --locked -- --list       # current tests and counts by target
cargo test --locked -p liltmd-core --lib          # engine unit tests
cargo test --locked -p liltmd-core --test fidelity # Markdown fixtures
cargo test --locked -p liltmd-render              # math + Mermaid renderers
cargo test --locked -p liltmd-app                 # app logic and headless UI
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

Use [stable Rust and the native build dependencies](DEPENDENCIES.md#reproducible-builds). The automated tests need no GPU or external services.

## 2. Engine tests (`liltmd-core`)

### 2.1 Unit tests in `src/*.rs`

| Module | What is covered |
| --- | --- |
| `document.rs` (14) | Byte-exact splice preservation (CRLF, trailing spaces, task syntax); multi-edit transactions; undo/redo round trips; new edit clears redo; atomicity on error; rejection of overlapping edits and non-character-boundary offsets (with multi-byte UTF-8); Unicode byte offsets; typing coalescing into one undo step; backspace coalescing; merge-window expiry; `changes_since` incremental replay; line helpers on CRLF; isolated text snapshots and `inverse_for` matching the history helper. |
| `transaction.rs` (4) | `minimal_diff` on insert/delete/identical and UTF-8 boundaries; inverse round trip; multi-edit `apply_to_string`. |
| `markdown.rs` (24) | Block types including thematic breaks and HTML, Unicode and CRLF byte ranges, nested lists, table cells and alignment, quoted front matter, footnotes, math, outline anchors, and incremental/fenced-code fast-path and fallback parsing. |
| `inline.rs` (5) | Inline span ranges and kinds (bold/italic/code/link/math/strike/footnote); `plain_text`; `toggle_inline_marker` wrap/unwrap/selection-includes-markers and whitespace preservation. |
| `edit.rs` (25) | Paragraph/list/quote conversions, block delete/duplicate/move, structural Enter (paragraph splits, list continuation and exit, task items, CRLF, UTF-8 selections, one-step undo), code language/content, table cell/row/column operations (CRLF, escaping, pipe-less and ragged rows, snippets), and link/image insertion. |
| `search.rs` (9) | Case-insensitive default and case-sensitive mode, whole-word, regex captures and `$n` expansion, literal replace-all, Unicode offsets, invalid regex error, empty pattern, next/prev wrap-around, zero-width matches skipped. |
| `files.rs` (4) | Invalid UTF-8/binary load rejection, recovery store round trip and pruning, corrupt snapshot files, and stable recovery keys. Atomic saves, BOM preservation and external change detection are covered by the fidelity `files` test. |
| `highlight.rs` (6) | Rust keywords/strings/comments/numbers with line reconstruction, checkpoints for open comments versus local renames, resumed comment scope until the closing delimiter, aliases and display names, unknown-language plain text, empty/multiline constructs without panic, Python. |
| `text.rs` (3) | Line helpers with CRLF/no final newline, character-boundary rounding, EOL detection. |
| `stats.rs` (3) | Words/chars/lines/reading time, empty document, CJK counted per character. |

### 2.2 Fidelity integration tests (`tests/fidelity.rs`)

16 real Markdown fixtures: `gfm_tables.md`, `task_lists.md`, `nested_lists.md`, `blockquotes.md`, `code_blocks.md`, `headings.md`, `inline_formatting.md`, `footnotes.md`, `math.md`, `frontmatter.md`, `toml_frontmatter.md`, `unicode.md`, `crlf.md` (real CRLF bytes), `edge_cases.md` (no final newline), `large_document.md` (≈198 KB) and `empty.md`, documented in `tests/fixtures/README.md`.

For every fixture the tests assert:

- **incremental parsing:** inserting `café`, four spaces, `- ` or CRLF at the first 24 line starts and at EOF matches a full parse in both directions (`parse_markdown_incremental` forwards and after the edit is undone);
- parsing never panics and every block/cell/content range is within bounds and on UTF-8 character boundaries, with the sliced bytes matching expectations;
- `edit::block_chunks` concatenation equals the file byte-for-byte (no gaps or overlaps);
- editing inside several leaf ranges preserves every byte outside the edited range, undo restores the original exactly, redo re-applies;
- construct-specific checks: front matter entries and body separation; GFM table shapes, alignment, cell/row/column edits and undo; task toggling changes only `[ ]`/`[x]`; outline ordering/uniqueness and heading/prefix conversions; code fences (content/info ranges, language/content edits, highlight reconstruction); math blocks and inline math; footnote definitions and references; Unicode/CRLF offsets; edge cases (thematic breaks, link reference definitions, edits at offset 0 and EOF); empty documents.
- **large document stress:** a generated multi-megabyte document parses within a generous bound, has the expected outline size, and survives 500 sequential edits with full undo restoring the original;
- **search** on fixtures (case, whole-word, regex, replace-all + undo);
- **files** with `tempfile`: atomic save/load round trip with and without BOM, stamp equality, external change detection, recovery snapshot round trip and `needs_recovery`;
- **fuzz-style safety:** 200 deterministic pseudo-random single-character insertions/deletions at random character boundaries on Unicode and edge-case fixtures; after every apply, the document text must equal a reference string mutated in parallel; `changes_since` applied incrementally must reproduce the new text; undoing everything must restore the original exactly.

Two real engine bugs were found by these tests and fixed (link reference definitions not collected; nested list conversion breaking indentation). Both tests are enabled and passing (see `docs/RETRO.md`).

## 3. Renderer tests (`liltmd-render`)

- **Math:** inline and display rendering, scripts, fractions, roots, overset/underset, substack, delimiters, matrices, array alignment and rules, unknown commands, malformed/arbitrary input safety, empty input height, and cache reuse, invalidation and bounds.
- **Mermaid:** flowchart parsing (shapes, edge styles, labels, chains, `&` groups, subgraphs, unsupported statements), cycle/self-loop and skip/back-edge routing, rank directions, long node/edge labels, sequence parsing (participants, all arrow forms, notes, nested blocks, autonumber), unsupported type cards, empty input, layout bounds and fit-scaling math, width scaling, arbitrary-input safety, render smoke tests, and cache reuse, invalidation and bounds.

## 4. App tests (`liltmd-app`)

- `app`: pane focus cues and Focus mode, read-only Preview (copy/drag, history, shortcuts, toolbar, task glyphs), pending-parse Source styles/wrapping and current-text search, regex replace, Source select-all and theme atlas refresh, sidebar layering, and screenshot demo/session isolation.
- `app::editor_interactions`: block-handle keyboard focus and moves, move menu, drag drop before and after scrolling with Undo, cancellation; Source caret-row tint in small and windowed documents with line numbers on and off, plus drag selection, Shift+Left and copied text in both sizes.
- `app_ui::automation`: scripted Tab events move focus between search chips before capture; benchmarks wait for the initial parse before editing and the last parse before reporting.
- `app_ui::modals`: multi-frame preset entry, blank/duplicate validation and replacement confirmation, deferred drafts, discard/restore, and retry after a real write failure during close or quit.
- `settings_ui`, `widgets`, `theme` and `themes`: dialog geometry at 680 × 460 and 130% max scale/density, responsive margins, about-row stacking, button/dialog theme tokens, switch accessibility metadata and stacking, dark input border/field contrast, built-in palette distinctness, primary-button AA contrast, control-label contrast, selection contrast, family lookup/fallback, custom theme files and `spec_from_palette`.
- `config`: disk round trips for legacy and current profiles, recent-file de-duplication and cap, and fallback for malformed JSON. Invalid font and cached release tests check that unrelated preferences, including the update opt-out, survive.
- `sync`: report queueing/following/echo suppression, disabled sync, tall blocks and proportional block mapping, exact byte anchors, and navigation landing/source-byte behavior.
- `commands`: demo documents are valid Markdown with the expected constructs (front matter, outline, tables, math blocks), and image path relativization.
- `views::visual`: slash removal across multibyte text, empty-document slash actions, conversions reopening the editor, snippets, undo and stale block indices, filtering; code/math edit state, byte-exact selection replacement, Enter/list rebinding, click mapping, preview reuse while a parse is pending, transaction offset mapping, and the ignored `bench_active_code_typing` timing test.
- `views::source`: style/range jobs equal fresh builds after edits, block shifts, undo, theme and font-size changes; UTF-8 window slices and search-mark shifting; deep code comment scope; window editing/selection and vertical targets; line metrics matching full-galley height; large-document bounded windows and edits.
- `rich`/`rich::table`: inline and source search marks (links, math, CRLF, Unicode, invalid ranges), code-card and tall-card layout reuse/deferral, table geometry cache correctness/bounds and cached-frame cell layout counts, and visible-cell marks.
- `views::table_ui` and `views::outline`: visual table alignment, virtualization, draft commits and offscreen active-cell editing; wrapped, long and indented outline windows.
- `doc` (parse/snapshot workers): snapshots coalesce to the newest version, `Drop` flushes pending writes, cancellation/removal and multiple documents; pending snapshots materialize off-thread; parse snapshots match a full parse and incremental worker revisions match full parses; external-change content hashing and source line-index reuse.

Run `cargo test --locked -p liltmd-app app_ui::modals` for the dialog flows. After changing scale or focus handling, run `cargo test --locked -p liltmd-app -- --test-threads=8` to catch interference between UI tests. Compare painted sizes with the requested scale, not a second read of the font helper.

## 5. UI verification: automation screenshots and scripted input

The real binary renders its real UI into a PNG and exits; no user preferences are read or written (`Config::default()`; recovery prompts suppressed). Both themes must be inspected.

```powershell
# from the repo root, debug or release build
target\debug\liltmd.exe --screenshot out.png --theme light --demo default --preset default
target\debug\liltmd.exe --screenshot geist-visual.png --theme light --demo geist --preset default
target\debug\liltmd.exe --screenshot geist-preview.png --theme dark --demo geist --preset split
target\debug\liltmd.exe --screenshot out.png --theme dark  --demo math --preset wysiwyg
target\debug\liltmd.exe --screenshot updates.png --theme dark --demo updates --width 680 --height 460 --ui-scale 1.3 --chrome-density 2
target\debug\liltmd.exe --screenshot out.png --theme light --demo table_edit --preset default
target\debug\liltmd.exe --screenshot out.png --theme light --demo slash --preset default
target\debug\liltmd.exe --screenshot out.png --theme light --demo select --preset default
target\debug\liltmd.exe --screenshot out.png --theme light --demo typing --preset wysiwyg --type "Native **Markdown** editing. "
```

The `updates` demo uses a simulated newer release. Check the status bar and the dialog actions in both themes. Automation skips GitHub checks and does not save the simulated release.

Demos: `default` (full feature document), `table` (two tables), `table_edit` (opens a cell with the contextual toolbar), `math` (formulas), `slash` (opens the slash menu), `select` (selects a paragraph in the inline editor to show the floating toolbar), `typing` (opens the first paragraph with its text selected and injects real text input through the input queue, replacing the selection; the example text includes `**Markdown**` so the editor and preview visibly render bold), `newdoc` (creates a brand-new document after loading the demo; pair with `--type` to type injected text straight into it, the regression check that a new document accepts keystrokes without a click), `mono` (document typeface set to IBM Plex Mono), `search` (fills find/replace), `settings`, `shortcuts`, `about`, `quit` (opens the save-before-quitting modal), `focus` (distraction-free mode), `empty`, `long` (generated 60-section document), `welcome` (no document). Presets are case-insensitive. Additional flags: `--theme-family <liltmd|solarized|gruvbox|nord|catppuccin|tokyo-night|github|custom:<name>>`, `--ui-scale <0.8-1.3>`, `--chrome-density <0|1|2>`, `--open <path>`, `--width <px>`, `--height <px>`, `--keep-open`.

To refresh the four [README](../README.md) images, run the release binary from the repository root. Check that the Appearance capture shows Geist selected and that Split still shows distinct source and document fonts.

```powershell
target\release\liltmd.exe --screenshot docs/screenshots/light-split.png --theme light --demo default --preset split --width 1200 --height 800
target\release\liltmd.exe --screenshot docs/screenshots/dark-visual.png --theme dark --demo math --preset default --width 1200 --height 800
target\release\liltmd.exe --screenshot docs/screenshots/light-settings.png --theme light --demo settings --width 1200 --height 800
target\release\liltmd.exe --screenshot docs/screenshots/theme-gruvbox-dark.png --theme dark --theme-family gruvbox --demo table_edit --preset default --width 1200 --height 800
```

The [reference images](screenshots/) also cover Welcome, About, typing, Focus, the slash menu, selection, Find, shortcuts, quit confirmation, new document input, mono text, 125% scale, Roomy density, and alternate themes.

Choose a layout with `--preset default`, `source`, `split`, `wysiwyg`, `writing`, or `reading`. At the default window size and scale, use these commands to check focus and pointer input:

```powershell
target\debug\liltmd.exe --screenshot menu.png --theme light --demo welcome --click '24,21'
target\debug\liltmd.exe --screenshot keyboard.png --theme dark --demo settings --keys 'Tab,Ctrl+N,Tab'
target\debug\liltmd.exe --screenshot tabs.png --theme dark --demo default --width 680 --height 460 --ui-scale 1.3 --chrome-density 2 --keys 'Ctrl+N,Ctrl+N,Ctrl+N,Ctrl+N,Ctrl+N' --frames 80
target\debug\liltmd.exe --screenshot preview.png --theme dark --demo default --preset wysiwyg --click '1020,380'
```

Check that **File** opens its menu. In Settings, Tab should stay inside the dialog and Ctrl+N should not open a document. In the tabs capture, the last tab and **+** should be visible below the menus. Clicking Preview should show **Preview active** and **Select text to copy**.

`--click` accepts semicolon-separated `x,y` pairs. Set `--click-frame <n>` to schedule the first click (default frame 30). Clicks run before `--keys` and `--type`.

`--keys` sends one comma-separated key token every two frames. `--type` sends a single text event to the focused editor. If PowerShell changes the quoting, set `LILTMD_KEYS` or `LILTMD_TYPE` instead of passing the corresponding flag.

Capture waits for pending input. Use `--frames` to wait longer, for example to see the document after the two-second Focus cue disappears.

**What screenshots have caught (details in RETRO):** dock tabs stretching to full width, panels painted in the wrong order (toolbar overlapping the tab bar), white scrollbars in dark mode and near-opaque dark scrollbars in light mode, a Math card painting text below its box, matrices with overlapping delimiters, the recovery modal appearing in automation runs, a table cell edit being cleared on the next frame, inline selection collapsing to a caret, the floating toolbar covering the selected line near the top, automation runs hanging after capture, and an unquoted `--type` argument being treated as files.

## 6. Performance benchmarks

`--bench` drives 40 single-character edits through the real edit → parse → render loop and reports frame times, edit-to-parse latency, startup time and RSS. Results and methodology are in `docs/PERFORMANCE.md`. Benchmarks should be run with `--release`; the debug profile is useful for checking correctness of the report format only.

## 7. Manual QA checklist

These items are not fully covered by automation and should be checked by hand before a release:

- [ ] **Native dialogs:** Open, Save, Save As and the unsaved-close prompt use the OS dialogs; paths with spaces and non-ASCII names.
- [ ] **Drag and drop:** dropping one or several `.md` files from Explorer/Finder opens them in tabs; dropping a folder is ignored safely.
- [ ] **Docking gestures:** drag a pane tab onto another pane to tab it, onto an edge to split, and out of the window to detach; drag a floating pane back; resize separators; close panes and re-open from the View menu; restart the app and confirm the layout persisted.
- [ ] **Settings navigation:** Open Settings from the editor. Try all six categories at 680 × 460 with 130% scale and Roomy density. Tab and Shift+Tab should bring each focused control into view. Close with **X** or Escape. After a keyboard close, type in the editor without clicking.
- [ ] **Settings changes:** Check that theme, scale, density, typeface, and size changes apply immediately and persist after restart. Cancel a typography or workspace reset and verify that nothing changes.
- [ ] **Theme files:** Open the themes folder, add a custom JSON file, reload the theme files, and save the current theme. Confirm that an invalid file shows an error.
- [ ] **New document focus:** `Ctrl+N` from every preset (Default, Source, Split, WYSIWYG, Writing, Reading) followed by typing inserts text immediately without clicking.
- [ ] **Pane tab context menu:** egui_dock's actions (close, etc.) work and don't break the layout; save a custom preset, switch between presets, rename/delete a custom preset, reset to defaults.
- [ ] **Keyboard navigation:** Tab through menus, dialogs, toolbar, settings; Space/Enter activate; Esc closes popups and focus mode; shortcuts are not triggered while a modal is open.
- [ ] **Undo/redo across views:** edit in Visual, undo from the menu, edit in Source, redo; coalescing behaves like typical editors.
- [ ] **IME / input methods:** with a CJK IME (e.g. Japanese or Chinese), compose and confirm text in the Visual inline editor and Source editor; composition text appears and commits at the caret; emoji picker input works.
- [ ] **Preview selection:** Double-click a word, then drag across several words that include a link. The link should stay closed. Check that **Copy** and **Find** use the new selection. Repeat with a fast drag.
- [ ] **Clipboard:** copy selected rendered text from Preview; copy code from a code card's Copy button; paste multi-line text into Visual and Source.
- [ ] **External changes:** modify an open clean file externally → banner appears, Reload works; modify a dirty file → conflict banner, Save a copy and Keep mine behave; delete the file → missing banner, Save writes it back.
- [ ] **Crash recovery:** set `LILTMD_DATA_DIR` to a fresh test directory. Use disposable files and wait for snapshots in `recovery/` before forcing only the test app to exit. Relaunch with the same directory and no automation flags. Check long paths, scrolling and the fixed footer. Cancel both discard confirmations, then discard one draft. Verify the others remain.
- [ ] **Deferred drafts:** choose **Decide later**. Open and close the original file without editing it. Relaunch and restore the draft. Verify the tab has unsaved changes and the backup remains until you save.
- [ ] **Settings switches:** with a screen reader, Tab to a switch. Verify the spoken name matches the row label and the checked state changes when you press Space.
- [ ] **Save errors:** deny write access to a test destination. Try Save, closing an inactive tab and Save all before quitting. Cancel the native Save as picker and verify the error remains. Restore permission and retry. Verify the correct file contents and that only the requested close or quit occurs.
- [ ] **Presets:** type a name without clicking the field, submit with Enter, then try a blank, built-in and duplicate name. Check Tab reaches Cancel and Escape backs out of replacement without losing the name.
- [ ] **High DPI:** at 125%, 150% and 200% scaling, text, icons, hairlines and the caret stay crisp and aligned; window minimum size keeps the layout usable.
- [ ] **Platform file associations:** after installing, double-clicking `.md` files opens LiltMD (Windows installer, macOS bundle `CFBundleDocumentTypes`, Linux `.desktop` MimeType).
- [ ] **Both themes:** toggle System/Light/Dark in Settings; check hover, focus, selection, table editing, block menu, slash menu, toasts, banners and modals in each.

## 8. Adding tests

- Engine change → unit test in the module plus, for Markdown constructs, a fixture and assertion in `tests/fidelity.rs`.
- Renderer change → parser/layout unit test, and a `show_math`/`show_mermaid` or `ctx.run_ui` smoke test when painting changes.
- UI change → pure-logic test where possible; otherwise add or extend a `--demo` state and capture light+dark screenshots; for the visual editor's edit/commit path, extend the `typing` automation.
- Record any defect found and its resolution in `docs/RETRO.md`.
