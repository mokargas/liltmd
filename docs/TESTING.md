# Testing Seemd

Seemd is tested at three layers: engine tests (headless, fast, exhaustive), renderer tests (painter smoke tests through egui's test harness), and real-UI automation (the actual binary rendering to PNG or injecting keystrokes). `docs/RETRO.md` records the defects these layers caught.

## 1. Running the suite

```bash
cargo test --workspace                          # everything (159 tests, < 5 s)
cargo test -p seemd-core                        # engine unit tests
cargo test -p seemd-core --test fidelity        # Markdown fixtures
cargo test -p seemd-render                      # math + Mermaid renderers
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Environment: Rust 1.89+ (measured on 1.100), no external services, no GPU required for tests.

## 2. Engine tests (`seemd-core`, 104 tests)

### 2.1 Unit tests (83, in `src/*.rs`)

| Module | What is covered |
| --- | --- |
| `document.rs` (12) | Byte-exact splice preservation (CRLF, trailing spaces, task syntax); multi-edit transactions; undo/redo round trips; new edit clears redo; atomicity on error; rejection of overlapping edits and non-character-boundary offsets (with multi-byte UTF-8); Unicode byte offsets; typing coalescing into one undo step; backspace coalescing; merge-window expiry; `changes_since` incremental replay; line helpers on CRLF. |
| `transaction.rs` (4) | `minimal_diff` on insert/delete/identical and UTF-8 boundaries; inverse round trip; multi-edit `apply_to_string`. |
| `markdown.rs` (16) | Headings (ATX with closing hashes, setext), Unicode columns → byte ranges, fenced code (info range, content, unclosed at EOF), lists/tasks/nested lists, tables (alignments, cells, backslash-escaped pipes, no outer pipes), YAML front matter entries with quoted colons, footnote definitions and markers, blockquote children, math blocks, thematic breaks/HTML, unique outline anchors, CRLF ranges, `all_blocks` nesting. |
| `inline.rs` (5) | Inline span ranges and kinds (bold/italic/code/link/math/strike/footnote); `plain_text`; `toggle_inline_marker` wrap/unwrap/selection-includes-markers and whitespace preservation. |
| `edit.rs` (17) | Every targeted operation: heading level changes (ATX/closing hashes/setext/paragraph), paragraph↔list↔task↔quote conversions including multi-line quoting and list marker stripping, block delete (middle, first, last with blank-line cleanup), duplicate, move up/down including separator handling at EOF, task toggling, code language/content, table cell edit, row insert (header/body/append without trailing newline)/delete, column insert/delete, alignment set/cycle, link and image insertion, toggle inline. |
| `search.rs` (9) | Case-insensitive default and case-sensitive mode, whole-word, regex captures and `$n` expansion, literal replace-all, Unicode offsets, invalid regex error, empty pattern, next/prev wrap-around, zero-width matches skipped. |
| `files.rs` (7) | Atomic save/load with BOM, no temp leftovers, overwrite, rejection of UTF-16/binary/invalid UTF-8, external change detection (unchanged/changed/missing), recovery store round trip and prune, corrupt snapshot tolerance, `needs_recovery` against disk, stable recovery keys. |
| `highlight.rs` (5) | Rust keywords/strings/comments/numbers with line reconstruction, unknown language plain text, aliases and display names, empty and multi-line constructs without panic, Python. |
| `text.rs` (3) | Line helpers with CRLF/no final newline, character-boundary rounding, EOL detection. |
| `stats.rs` (3) | Words/chars/lines/reading time, empty document, CJK counted per character. |

### 2.2 Fidelity integration tests (21, `tests/fidelity.rs` over `tests/fixtures/*.md`)

16 real Markdown fixtures: `gfm_tables.md`, `task_lists.md`, `nested_lists.md`, `blockquotes.md`, `code_blocks.md`, `headings.md`, `inline_formatting.md`, `footnotes.md`, `math.md`, `frontmatter.md`, `toml_frontmatter.md`, `unicode.md`, `crlf.md` (real CRLF bytes), `edge_cases.md` (no final newline), `large_document.md` (≈198 KB) and `empty.md`, documented in `tests/fixtures/README.md`.

For every fixture the tests assert:

- parsing never panics and every block/cell/content range is within bounds and on UTF-8 character boundaries, with the sliced bytes matching expectations;
- `edit::block_chunks` concatenation equals the file byte-for-byte (no gaps or overlaps);
- editing inside several leaf ranges preserves every byte outside the edited range, undo restores the original exactly, redo re-applies;
- construct-specific checks: front matter entries and body separation; GFM table shapes, alignment, cell/row/column edits and undo; task toggling changes only `[ ]`/`[x]`; outline ordering/uniqueness and heading/prefix conversions; code fences (content/info ranges, language/content edits, highlight reconstruction); math blocks and inline math; footnote definitions and references; Unicode/CRLF offsets; edge cases (thematic breaks, link reference definitions, edits at offset 0 and EOF); empty documents.
- **large document stress:** a generated multi-megabyte document parses within a generous bound, has the expected outline size, and survives 500 sequential edits with full undo restoring the original;
- **search** on fixtures (case, whole-word, regex, replace-all + undo);
- **files** with `tempfile`: atomic save/load round trip with and without BOM, stamp equality, external change detection, recovery snapshot round trip and `needs_recovery`;
- **fuzz-style safety:** 200 deterministic pseudo-random single-character insertions/deletions at random character boundaries on Unicode and edge-case fixtures; after every apply, the document text must equal a reference string mutated in parallel; `changes_since` applied incrementally must reproduce the new text; undoing everything must restore the original exactly.

Two real engine bugs were found by these tests and fixed (link reference definitions not collected; nested list conversion breaking indentation) — both tests are enabled and passing (see `docs/RETRO.md`).

## 3. Renderer tests (`seemd-render`, 21 tests)

- **Math (21 total with Mermaid):** parser tests for scripts/fractions, roots/delimiters/matrices, unknown commands and malformed input (`\frac{`, stray `}`, `x^^2`, unclosed `\left(`); box-model size positivity; empty input; and `egui::__run_test_ui` smoke renders for `x^2`, `\frac{a}{b}`, sums, matrices, `\left(\frac{1}{x}\right)`, `\sqrt[3]{x}`, `\text{if } x \ge 0`, integrals, `cases`, and accents, in both display and inline modes.
- **Mermaid:** flowchart parsing (shapes, edge styles, labels, chains, `&` groups, subgraphs, directives), cycle handling, rank directions, sequence parsing (participants, all arrow forms, notes, nested blocks, autonumber), unsupported type cards, empty input, layout bounds and fit-scaling math, plus render smoke tests.

## 4. App logic tests (`seemd-app`, 32 tests)

- `config`: round trip through disk, recent-file de-duplication and cap, corrupt config falls back to defaults.
- `sync`: reporting queues other views, following views do not echo back, `navigate_to` queues all views, disabled sync ignores reports.
- `commands`: demo documents are valid Markdown with the expected constructs (front matter, outline, tables, math blocks), image path relativization, table snippet helper.
- `themes`: built-in theme specs are valid and distinct for light/dark, a spec derives a full palette with contrast on accent fills, family lookup and fallback, custom theme JSON files round-trip through disk with invalid files reported and skipped, family list de-duplication, `spec_from_palette` round trip.
- `views::visual` (slash commands): removal range is char-safe for multibyte text and stale indices, every slash action is safe on an empty document and produces the expected Markdown, conversions reopen the editor, snippets replace empty paragraphs/open code editors, actions undo, stale block indices are tolerated, command filtering handles unknown/unicode queries.
- `views::source` (style cache): cached job equals a fresh build after edits, block shifts and undo; cache invalidates on theme and font-size changes.
- `doc` (snapshot worker): snapshots coalesce to the newest version, `Drop` flushes pending writes, cancelled snapshots are not rewritten after removal, multiple documents are written.

## 5. UI verification: automation screenshots and scripted input

The real binary renders its real UI into a PNG and exits; no user preferences are read or written (`Config::default()`; recovery prompts suppressed). Both themes must be inspected.

```powershell
# from the repo root, debug or release build
target\debug\seemd.exe --screenshot out.png --theme light --demo default --preset default
target\debug\seemd.exe --screenshot out.png --theme dark  --demo math --preset wysiwyg
target\debug\seemd.exe --screenshot out.png --theme light --demo table_edit --preset default
target\debug\seemd.exe --screenshot out.png --theme light --demo slash --preset default
target\debug\seemd.exe --screenshot out.png --theme light --demo select --preset default
target\debug\seemd.exe --screenshot out.png --theme light --demo typing --preset wysiwyg --type "Native **Markdown** editing. "
```

Demos: `default` (full feature document), `table` (two tables), `table_edit` (opens a cell with the contextual toolbar), `math` (formulas), `slash` (opens the slash menu), `select` (selects a paragraph in the inline editor to show the floating toolbar), `typing` (opens an empty paragraph and injects real text input through the input queue; the injected text includes `**Markdown**` so the editor and preview visibly render bold), `newdoc` (creates a brand-new document after loading the demo, then types injected text straight into it — the regression check that a new document accepts keystrokes without a click), `mono` (document typeface set to IBM Plex Mono), `search` (fills find/replace), `settings`, `shortcuts`, `about`, `quit` (opens the save-before-quitting modal), `focus` (distraction-free mode), `empty`, `long` (generated 60-section document), `welcome` (no document). Presets are case-insensitive. Additional flags: `--theme-family <seemd|solarized|gruvbox|nord|catppuccin|tokyo-night|github|custom:<name>>`, `--ui-scale <0.8-1.3>`, `--chrome-density <0|1|2>`.

Reference captures live in `docs/screenshots/` (29 images: light and dark visual, WYSIWYG+math, split, source, table editing, slash menu, selection toolbar, find, settings, welcome, focus, about, shortcuts, quit confirmation, typing in both themes, table, new document autofocus + typing, mono typeface, interface scale 125%, and four alternate theme sets).

**Scripted typing:** `--type` pushes an `egui::Event::Text` at the start of frame 8, so the text is handled by the focused `egui::TextEdit` exactly like a user keystroke and flows through the visual editor's buffer → minimal diff → `Document::apply` → parse → preview pipeline. The `typing` screenshot is the regression check for the whole WYSIWYG commit path.

**What screenshots have caught (details in RETRO):** dock tabs stretching to full width, panels painted in the wrong order (toolbar overlapping the tab bar), white scrollbars in dark mode and near-opaque dark scrollbars in light mode, a Math card painting text below its box, matrices with overlapping delimiters, the recovery modal appearing in automation runs, a table cell edit being cleared on the next frame, inline selection collapsing to a caret, the floating toolbar covering the selected line near the top, automation runs hanging after capture, and an unquoted `--type` argument being treated as files.

## 6. Performance benchmarks

`--bench` drives 40 single-character edits through the real edit → parse → render loop and reports frame times, edit-to-parse latency, startup time and RSS. Results and methodology are in `docs/PERFORMANCE.md`. Benchmarks should be run with `--release`; the debug profile is useful for checking correctness of the report format only.

## 7. Manual QA checklist

These items are not fully covered by automation and should be checked by hand before a release:

- [ ] **Native dialogs:** Open, Save, Save As and the unsaved-close prompt use the OS dialogs; paths with spaces and non-ASCII names.
- [ ] **Drag and drop:** dropping one or several `.md` files from Explorer/Finder opens them in tabs; dropping a folder is ignored safely.
- [ ] **Docking gestures:** drag a pane tab onto another pane to tab it, onto an edge to split, and out of the window to detach; drag a floating pane back; resize separators; close panes and re-open from the View menu; restart the app and confirm the layout persisted.
- [ ] **Settings window:** the X inside the window and the window's own close affordance both dismiss it; changing theme mode, theme set, interface scale, interface density, typeface and sizes updates the UI live and persists after restart; Reload theme files / Save current as theme file / Open themes folder work with a custom JSON file dropped into the themes directory; an invalid theme file shows an error line.
- [ ] **New document focus:** `Ctrl+N` from every preset (Default/Visual, Source, Split, WYSIWYG, Writing, Reading) followed by typing inserts text immediately without clicking.
- [ ] **Pane tab context menu:** egui_dock's actions (close, etc.) work and don't break the layout; save a custom preset, switch between presets, rename/delete a custom preset, reset to defaults.
- [ ] **Keyboard navigation:** Tab through menus, dialogs, toolbar, settings; Space/Enter activate; Esc closes popups and focus mode; shortcuts are not triggered while a modal is open.
- [ ] **Undo/redo across views:** edit in Visual, undo from the menu, edit in Source, redo; coalescing behaves like typical editors.
- [ ] **IME / input methods:** with a CJK IME (e.g. Japanese or Chinese), compose and confirm text in the Visual inline editor and Source editor; composition text appears and commits at the caret; emoji picker input works.
- [ ] **Clipboard:** copy selected rendered text from Preview; copy code from a code card's Copy button; paste multi-line text into Visual and Source.
- [ ] **External changes:** modify an open clean file externally → banner appears, Reload works; modify a dirty file → conflict banner, Save a copy and Keep mine behave; delete the file → missing banner, Save writes it back.
- [ ] **Crash recovery:** make edits without saving, kill the process, relaunch → recovery prompt offers the draft, Restore opens it dirty, Discard removes it; clean documents do not prompt.
- [ ] **High DPI:** at 125%, 150% and 200% scaling, text, icons, hairlines and the caret stay crisp and aligned; window minimum size keeps the layout usable.
- [ ] **Platform file associations:** after installing, double-clicking `.md` files opens Seemd (Windows installer, macOS bundle `CFBundleDocumentTypes`, Linux `.desktop` MimeType).
- [ ] **Both themes:** toggle System/Light/Dark in Settings; check hover, focus, selection, table editing, block menu, slash menu, toasts, banners and modals in each.

## 8. Adding tests

- Engine change → unit test in the module plus, for Markdown constructs, a fixture and assertion in `tests/fidelity.rs`.
- Renderer change → parser/layout unit test, and a `show_*` smoke test under `egui::__run_test_ui` when painting changes.
- UI change → pure-logic test where possible; otherwise add or extend a `--demo` state and capture light+dark screenshots; for the visual editor's edit/commit path, extend the `typing` automation.
- Record any defect found and its resolution in `docs/RETRO.md`.
