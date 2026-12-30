# Retrospective

## Document tabs and Preview

- The file tab strip drew a second line above the separator that egui already draws. The tabs now reach the panel separator, and the active underline spans the full tab width.
- Pane tabs kept an inset underline and fixed padding after the file tabs changed. Both now use the same underline and strip height. The dock derives its top padding from the file tab layout.
- A single view could have an underline but no selected background until the dock gained focus. The active document view now gets the same highlight as the active file tab before the first click.
- Closing several tabs shifts their indices. The close queue tracks document IDs through save prompts and retries, so it cannot close a neighbour by mistake.
- Preview underlined links it could not open. It now checks the destination before styling the label and opens relative Markdown links in the editor.
- A second drag or a fast drag could highlight text without showing **Copy** and **Find**. Preview now clears the previous selection on a new press unless you hold Shift. It also records the final pointer position on release.
- Long jumps could land past the heading. Preview now waits for the destination's outline, measures the space between blocks, and corrects the scroll offset after layout.
- Clippy 1.101 in CI flagged three needless borrows that 1.100 missed locally. Preview now passes the link hit-test closure directly to `and_then` for press, hover and release.

## 0.4.0 release checks

- The Fira Sans bold italic family pointed to a missing face. It now uses the bundled Medium Italic face. A test checks that every family's primary face exists for each interface font.
- An unknown interface font or invalid cached release made the entire profile fail to load. That could turn automatic update checks back on. Each field now falls back independently. Disk tests cover the opt-out, recent files, layout preset, and valid cached releases across a save and reload.
- A same-length external edit with a restored timestamp escaped polling. Save now checks disk content after syncing the temporary file and before renaming it. This is not a filesystem lock: a simultaneous write between the check and rename can still race.
- The recovery worker omitted the UTF-8 BOM flag. New snapshots carry it. Older drafts still load with the previous no-BOM default. The store checks the key against the filename before offering or pruning a draft, and compares the snapshot again before deletion.
- A stopped parser left large documents loading indefinitely. The editor uses its synchronous parser if the worker is unavailable. A regression test stops the worker with a parse pending.
- Windowed Source dropped events after the first edit in a frame. It now applies them in order, uses current lines for vertical movement after an edit, and keys cached highlighting by slice position and style as well as text. A regression covers inserting a multibyte character and pressing Up together.
- A wide cell outside the initial table sample could paint over its neighbour. Each cell now clips its text to its column without measuring every row.
- Inno Setup pads `ProductVersion` with spaces. CI trims the field before comparing it with the Cargo version so a matching installer passes and a stale one fails.

Each entry describes the build at that stage. For current behaviour, see [Architecture](ARCHITECTURE.md). For repeatable checks, see [Testing](TESTING.md) and [Performance](PERFORMANCE.md).

## Stage 1: Technical feasibility and architecture

**What was validated first**

- Toolchain: `rustc`/`cargo` 1.100 (workspace `rust-version` 1.89), Windows 11 x64, MSVC toolchain.
- A minimal `eframe` 0.38.1 window with the `wgpu` backend rendered and saved a PNG through `Context::request_screenshot` (the callback API replaced the older event-based screenshot). First-frame and average per-frame time printed from the real app.
- Crate compatibility checked from the registry sources before committing to the architecture: `egui_dock` 0.23 and `egui_commonmark` 0.27 both depend on `egui` 0.38, `egui-phosphor` 0.15 depends on `egui` 0.38, `rfd` 0.18 is the current native dialog crate. Licences: MIT / MIT-or-Apache / BSD-2-Clause (comrak); all compatible with MIT.
- egui 0.38 API differences confirmed from source rather than memory: `Panel::top/bottom/left/right` replace `TopBottomPanel`/`SidePanel`; `ctx.set_visuals_of` + `ctx.all_styles_mut` replace `ctx.style_mut`; `ColorImage::resolution()` replaces `size()`; `ScrollArea` state exposes `clamped_offset()`/`offset()` (deprecated); `Id::new` is deprecated; `DroppedFile` is a trait with `path()`; `TextEditOutput.response` is a `WidgetAtomResponse` wrapping `Response`.
- Fonts: Fira Sans, Spectral and IBM Plex Mono (SIL OFL 1.1) were fetched from the `google/fonts` repository with their `OFL.txt` files and bundled so the app looks identical on all platforms. The Phosphor regular font is registered as `"phosphor"` family and fallback.

**Decision: `egui_commonmark` was prototyped and then replaced**

`egui_commonmark` 0.27 was included in the workspace and its renderer inspected. It renders Markdown through egui `RichText`, which has only one font family at a time: `strong()` changes colour/weight flags but cannot select a bold font face, so bold text in a Spectral document was merely recoloured, and `Heading` styling derives sizes from the theme's heading/body text styles rather than the document's configurable scale. It also gives no per-block anchor mapping for synchronized scrolling. Rather than ship a visually compromised preview, the app uses a shared native rich-text engine (`rich.rs`) built on the same block model and bundled bold/italic faces. `egui_commonmark` was removed from the dependencies (documented under "Evaluated but not adopted" in `docs/DEPENDENCIES.md`).

## Stage 2: Document engine (`liltmd-core`)

**Built:** Rope-backed `Document` with validated atomic `Transaction`s, inverse-edit undo/redo, typing/backspace coalescing, a 512-entry revision log for incremental view sync; comrak block model with byte ranges for every construct; pulldown-cmark inline spans; pure targeted edit operations; search/replace; syntect highlighting; atomic file IO, external-change detection and a recovery store; stats.

**Defects found by tests while building**

- `Document::apply` originally copied the whole rope into a `String` to validate character boundaries on every edit. Replaced with direct rope boundary checks (`byte_to_char`/`char_to_byte` round-trip), which is O(edits) and avoids an O(n) copy per keystroke.
- Backspace coalescing did not merge because the merged inverse edit's `end` was miscomputed and the condition required the *new* inverse text to be empty (deletions have non-empty inverse text). Fixed and covered by the coalescing tests.
- `Transaction::apply_edits_to_string` treated edges as pre-edit coordinates while the revision log stores sequential edits. Split into two functions with explicit semantics: `apply_to_string` (sorted, non-overlapping, pre-edit coordinates) and `apply_edits_to_string` (sequential replay for log entries).
- Heading closing-hash stripping left a trailing space ("Heading ") in the content range; fixed by trimming whitespace after removing the closing sequence, both in block parsing and outline collection.
- On lines with non-ASCII text, comrak's `sourcepos` columns gave unreliable byte offsets for ATX headings. `markdown.rs` now computes the heading content range directly from the source line.
- Table splitting logic was rewritten once after review; the first version had a convoluted tail-cell condition that mishandled rows without trailing pipes and escaped pipes. The current splitter is covered by tests for both.
- `blockquote` prefixes were styled at the wrong offsets for nested lines until the quote-marker pass was changed to scan line starts.

**Defects found later by the fidelity suite (Stage 3.5)**

1. **Link reference definitions were never collected.** `ParsedDoc::link_refs` was always empty because `comrak_options()` did not set `parse.leave_link_reference_definitions = true`, so comrak consumed definitions and never produced the AST nodes `collect_link_refs` looked for. The fidelity test uncovered it; fixed by enabling the option and skipping `LinkReferenceDefinition` nodes in block construction (they are metadata, not rendered blocks). The previously ignored test now passes.
2. **Converting a nested list to another list kind broke the structure.** `set_block_prefix` replaced each item's marker with one of a different width (`- ` → `1. `) without re-indenting continuation and nested lines, so one list split into several. Fixed by emitting compensating insert/delete of leading spaces on the item's continuation lines when the marker width changes; the ignored test now passes.

**Quirks documented, not bugs:** inline `parse_inlines` called on a paragraph slice without the document's footnote definitions reports footnote refs as text (expected pulldown-cmark behaviour); an unclosed fence's `content.end` reaches EOF including the final newline while `block.range.end` excludes it.

## Stage 3: Application shell, design system, docking, files

**Built:** `fonts.rs`, `theme.rs` (Palette/SyntaxPalette/Metrics/TypographySettings/global style), `widgets.rs` (bespoke controls), `workspace.rs` (panes, presets, dock style), `config.rs`, `doc.rs`, `app.rs`, `app_ui.rs`, `commands.rs`, `settings_ui.rs`, `automation.rs`.

**Defects found in screenshots and fixed**

- **Panel order:** the toolbar panel was added before the tab bar, putting the toolbar above the tabs and visually merging with the top bar. Reordered so the tab strip is on top and the toolbar below it, as designed.
- **Dock tab stretched to the full pane width** ("Visual" centred in a full-width tab). `egui_dock`'s `fill_tab_bar` was true; set to false so tabs are compact as in other editors.
- **Scrollbars:** in light mode the scroll handle rendered almost black, in dark mode it rendered white. egui 0.38 paints the handle with `widgets.inactive.bg_fill` when `scroll.floating = false` (and `foreground_color = false`), while the global style had set `inactive.bg_fill` to the panel colour and the first attempt (setting it to the translucent `scrollbar` token) was overwritten because only one theme's visuals were being edited. Fixed by using `set_visuals_of` for both Light and Dark themes, setting `inactive/hovered/active.bg_fill` to the scrollbar tokens and `foreground_color = false`.
- **Recovery modal appeared in screenshot/benchmark runs**, obscuring the UI, because the snapshot from the previous automation run was still on disk and the "skip recovery in automation" flag was read *before* `app.automation` was assigned. Fixed by assigning `app.automation = auto` before the recovery check and skipping recovery entirely for automation runs.
- **Theme toggle and `--theme` flags:** `--theme dark` appeared to do nothing until the visuals were applied to both theme styles (see scrollbars above); switching theme now calls `set_theme(ThemePreference::…)` and sets both style tables.
- **`egui::Popup::menu` nested submenus** (Open recent, Workspace preset, Theme, Turn block into) replaced `ui.menu_button`, which is no longer the idiomatic API in 0.38. Fine-tuning frames, hover colours and the "✓" markers followed visual inspection.
- **Settings stepper order:** in the right-to-left setting rows the stepper rendered `− 17px +` with the value misaligned; reordered to `+ value −` for RTL layout and widened the value field to 56 px.
- **Inline markers in the Visual editor:** with `show_markers = true`, raw `**` characters were visible in the visual editor; changed the default to `false` (markers are hidden when not editing, dimmed while editing in place) to match Typora-like expectations. Settings exposes the toggle.
- **Welcome screen** recent list, buttons and kbd hints were adjusted after screenshot review (spacing, 520 px column, primary/secondary button pairing).

## Stage 4: Source editor, preview and synchronization

**Built:** per-block Markdown highlight job with line-number gutter and cursor-line tint; wrap/line-number settings; sync reporting via galley cursor mapping; incremental mirror sync via revision log; command palette of editing commands; `rich.rs` shared renderer; `views/preview.rs` with virtualization, standalone images and link preview; `sync.rs` with following/last-reported tracking.

**Performance defect found and fixed**

- The first source highlighter (copied from the conventional whole-document run approach) called `set_range` on a run vector covering the entire document for every styled span. Each call rebuilt the vector, making the job O(blocks × runs). On the 164 KB benchmark document this produced **240–680 ms per frame** in the Source preset and made the Split preset time out. Rewritten to compute local run lists per top-level block (small vectors) and append them in order: **10.5 ms p50** for the same document and the 1.6 MB document became usable (not measured for Source after the fix in the table; Visual/Reading measured).

**Other fixes**

- **Preview panes and table state:** the `egui_commonmark` cache field in `PreviewState` was removed with the crate; preview text and height caches are keyed by revision.
- **`sync::following_views_do_not_echo_back` test** initially failed because `take_pending` cleared the pending target without remembering it; added a `following` slot per view so a report landing near the target it was told to scroll to is treated as following rather than driving.
- **Stepper, chips, segmented control** were restyled after light/dark screenshots (contrast of selected segments, active chip border).

## Stage 5: WYSIWYG and contextual controls

**Built:** `views/visual.rs` (block virtualization, leaf hit testing, `InlineEditorHook`, code/math editor cards, slash menu, floating toolbar, block handles and drag reorder, block menu, task toggling, empty-document hint), `views/table_ui.rs` (cell editor, keyboard navigation, contextual toolbar, row/column/alignment operations), native math and Mermaid renderers in `liltmd-render`.

**Defects found in screenshots/tests and fixed**

- **Math rendered below its box.** Every text box was painted with its galley's top-left at the box origin while the box model measured distances from the baseline, so text sat `ascent` lower than intended; fractions, scripts and delimiters appeared detached or clipped by the card. Fixed by painting text at `y = -ascent` relative to the baseline. Verified in the math screenshot.
- **Matrix delimiters overlapping the content.** `Layouter::delimiter` took an absolute `x` but its internal coordinates were relative to the glyph box, so in `\left…\right` and in matrix environments the delimiter was drawn at `x + (x + offset)`. Rewritten so `delimiter(glyph, dw, top, bottom, px)` returns a draw list relative to the box left edge, and callers place it with an explicit child offset. Parentheses, brackets, braces, bars and angle brackets are now positioned correctly around matrices (checked by zoomed crop).
- **Slash menu appeared in the top-left corner.** The menu anchored at `caret_pos`, which was only set inside the editing hook and never persisted to the state after the first frame; the demo also opened with `/` appended inside the paragraph rather than as a lone `/`. Fixed: `caret_pos` is updated each frame and copied to the slash anchor; the demo opens the paragraph with a single `/`.
- **Selection collapsed to a caret on the first frame** (demo `select`). Two causes: `pending_cursor` was written back from the (unfocused) editor every frame and overwrote the pending selection, and egui ignores cursor state on an unfocused `TextEdit` so pending flags were cleared before focus arrived. Fixed by keeping `last_caret` as a separate always-updated value used for formatting/slash logic, and only clearing `select_all`/`restore_selection`/`pending_cursor` once the editor reports focus.
- **Floating toolbar covered the selected line** near the top of the viewport (selection toolbar was clamped to `viewport.top() + 6` even when there was no room above). It now flips below the selection when `sel_rect.top() - 42` would leave the viewport.
- **Table edit was cleared on the next frame** in the `table_edit` demo (and would have affected documents with two tables). `TableUiState::begin_block` reset the whole state (including the active cell) for every table block that was not the "live" one, so the second table's pass wiped the first table's active cell. Fixed by keeping a single live table state and giving non-live tables a scratch state; if the scratch state activates a cell it replaces the live state. The contextual toolbar (insert/delete rows and columns, alignment) now appears above the active table.
- **Typing demo typed into nothing.** The first automation tried to apply a transaction directly to the document (bypassing the editor), then a second version pushed `Event::Text` inside `handle_automation`, after the UI had already run for that frame, so the text was never delivered. Fixed by injecting the event *before* the frame's panels run (`inject_automation_input`), and improving the demo to start from a paragraph with `select_all` and type real text through the `TextEdit`: the screenshot shows "Native **Markdown** editing." in the editor (with markers dimmed while editing) and "Native **Markdown** editing." rendered bold in the preview. The status bar counts update from 7 to 8 words, and the preview updates in the same run.
- **`--type` with spaces broke the demo** (PowerShell passed words as extra file arguments → "Could not open editing: …"). The screenshot helper script now quotes every argument; `main.rs` also ignores unknown non-flag arguments only as files, which is correct CLI behaviour.
- **Automation exits:** screenshot runs occasionally timed out waiting for another repaint after the capture was requested. Fixed with repaint requests while capture is pending, a hard exit fallback after N frames, and a bench-side frame cap.
- **`egui::Event::Text` placement** and focus: the inline editor requests focus on the frame it is created; the injected text arrives on frame 8, after focus has settled.

## Stage 6: Visual refinement, accessibility, performance

- Captured and inspected both themes across all demos; tuned scrollbar colours, tab underline, heading hierarchy rules in Preview, quote rule, table header corner treatment, outline active marker, and the dark theme's accent-on-neutral contrast.
- `cargo clippy --workspace --all-targets -- -D warnings` brought to zero warnings: three real issues in engine code were fixed (an unreachable pattern in the optional-delimiter match, identical if/else branches in quote-prefix detection, manual `div_ceil`), dead helper functions removed, unused imports cleaned; app-level allows limited to the module header (`deprecated`, `dead_code` for the design-system surface, and a few style lints).
- Benchmarks run for six configurations (see `docs/PERFORMANCE.md`). Results meet the 60 FPS target at p90 in all configurations and at p99 for WYSIWYG/Reading; edit-to-preview p95 is 3.2–4.8 ms at 164 KB and ~90 ms (background worker, UI responsive) at 1.6 MB. A benchmark harness accuracy note: the first `--bench` run exited via a safety branch that never printed the report; the budget was moved and the early-exit for bench removed (replaced by a 400-frame cap after reporting).

## Stage 7: Cross-platform packaging and CI

- Generated the bespoke icon set (`scripts/make_icon.py`): warm paper rounded tile, folded page, ink "S" with persimmon underline/dot. Outputs 16–1024 px PNGs, multi-resolution ICO (DIB frames + PNG 256) and ICNS (icp4–icp6, ic07–ic14), verified by Pillow and by parsing the containers; runs are deterministic (identical SHA-256 across runs).
- Windows: Inno Setup script with `.md/.markdown/.mdown/.mkd` associations and Start Menu/Desktop icons, plus a portable-zip fallback in `build-installer.ps1` (zip fallback exercised locally; Inno Setup compiler unavailable on the build machine, flagged as unverified).
- macOS: `Info.plist` with `CFBundleDocumentTypes` and `net.daringfireball.markdown` UTI, `bundle.sh` producing `LiltMD.app` and zip (script syntax-checked and zip step exercised with a placeholder binary; codesign/ditto branches unavailable on Windows).
- Linux: `.desktop` entry with MimeType, `package.sh` producing a tarball with binary, desktop file, icon and docs; optional AppImage when `appimagetool` exists (not installed here).
- CI workflow: `check` job (fmt, clippy `-D warnings`, tests), `build` matrix across windows-latest/macos-latest/ubuntu-22.04 with packaging and artifact upload, and a `licenses` job producing a full transitive licence summary from `cargo metadata`.

## Design quality pass (passive anti-slop gate)

A second inspection pass over the rendered light and dark screenshots focused on generic defaults, ambiguity and wasted decoration, keeping the warm-paper/Spectral/persimmon direction intact.

**Fixed**

- **Modals vanished after one frame.** `show_modals` took `self.modal.take()` and only re-stored it when a modal requested to stay open; `ConfirmQuit`, `ConfirmCloseDoc`, `SavePreset` and the recovery prompt did not set `keep_open` themselves, so they were closed by the code immediately after being drawn. (Earlier the recovery prompt only appeared to persist because it was re-queued from the snapshot list every frame.) Modals are now cloned for display and restored when `keep_open` is true. Caught by adding a `quit` demo and inspecting its screenshot.
- **Keyboard shortcuts window was broken and doubled.** The window showed a default title bar *and* a repeated in-content heading, was unanchored so it opened in the top-left corner over the toolbar, had an inner 520 px minimum height that drew a ribbon without a visible list, and its scroll area clipped the list. Rewritten as a centred dialog with the standard title bar only, fixed 540 px width, an explicit `shortcuts-scroll` id, and all sections visible in a 500 px scroll area. About was centred the same way.
- **About window carried stale product facts.** It still described the Preview as "egui_commonmark with native math and Mermaid"; now reads "Native renderer with math and Mermaid" matching the shipped rich-text engine.
- **Table toolbar delete actions looked like the insert actions.** Row/column delete used the same `−` glyph as the other row/column buttons, so five near-identical icons in a row carried no cue about which two were destructive (a hover-only distinction, and a colour-only one if hovered). Delete row and delete column now use the `ROWS` and `COLUMNS` glyphs in the danger tone with a soft-red hover (`widgets::icon_button_danger`), the inserts keep their arrowed row/column glyphs, and all toolbar icons were evened to 15 px. The toolbar now reads in pairs: insert row above / below, delete row | insert column left / right, delete column | alignment.
- **Stepper direction in Settings.** Setting rows are laid out right-to-left, and the first stepper placed the buttons in the wrong order (`+` on the left, `−` on the right). Reordered so every stepper reads `− 17px +`, and the value field was widened to 56 px so `1000px` fits.
- **Outline empty-state helper text was truncated** by the sidebar's scroll area because the default `Label` wrapping was disabled in the narrow panel; the hint now wraps to two lines inside the column.
- **Math height was estimated with a flat 96 px before measurement.** Blocks were measured on first paint, so scroll targets and virtualization could be off for tall formulas (matrices, cases). Display math now lays out with the renderer's own box model (`math::math_size_for`) for the virtualization estimate and paints into a fixed-width measured card (`show_math_in`), so the block height is exact from the first frame and wide formulas scale to fit instead of overflowing the card. This removes the visible reflow when scrolling through the math demo and keeps sync anchors stable.
- **Reduced motion.** egui 0.38 has no OS reduced-motion query; added a persisted **Reduce motion** switch under Settings → Workspace that sets the global animation time to 0 and makes the switch widget snap to its final state.

**Reviewed and deliberately kept**

- The warm paper surfaces and persimmon accent are a deliberate identity, applied consistently in both themes (not a cream template: dark is a full espresso tonal system, tables, quotes, code cards and banners all draw from tokens).
- The gradient-free flat surfaces, 1 px hairlines, small radii and shadow-only-for-floating-things rule were checked across every surface; no card-in-card nesting, no decorative icon tiles, no animated entrances, no invented metrics or testimonials.
- The welcome screen's recent-files list, kbd hints and brand mark each carry information or brand character; the kbd row is the only decoration-like element and doubles as the primary shortcut reminder in the empty state.
- The Document header front-matter card is informational (shows parsed keys) and editable only in Source, which is honest about what it is; it is labelled "FRONT MATTER · YAML".
- Uppercase section labels (OUTLINE, RECENT FILES, APPEARANCE, FRONT MATTER) are used as functional group headers in dense panels, not as an eyebrow over every heading; document hierarchy is carried by Spectral size/weight.
- Interface copy was checked for the template em-dash cadence: the two theme tooltips now read "Dark theme. Click to switch to light." / "Light theme. Click to switch to dark.", the About blurb uses parentheses for the view list, and the missing-image card separates alt text and URL with a middot. Em-dashes remain only in the sample document content the editor opens (which is prose, not chrome) and in these docs.

## Feedback round: usability, typography, contrast, themes

User feedback after trying the built exe: cannot type in a new document; Settings not dismissed by its close button; icons very small, fonts/sizes not choosable; buttons need more contrast in the default theme; toolbars too tight (or make configurable); users want to bring their own themes or choose from common sets.

**Root causes and fixes**

- **New documents could not be typed into.** `new_document` created an empty `OpenDoc` and left every view unfocused. The Visual view showed a click-to-write hint but nothing had keyboard focus, so typing did nothing until the user clicked the hint; the Source view also needed a click. `new_document` now opens an inline edit on the empty document (`views::visual::begin_empty_edit`, a synthetic empty paragraph that adopts the first real block once text exists) *and* sets `SourceState::focus_requested`, which the Source editor consumes to call `request_focus` on its `TextEdit`. Whichever pane is active, a new document accepts keystrokes immediately. Verified by the `newdoc` demo with real `--type` injection: the text "Typed straight into a new document." appears in the document on the first try (`docs/screenshots/light-newdoc.png`), and the tab shows the unsaved dot and word count.
- **Settings close button did not work.** `show_settings_window` copied `self.settings_open` into a local `open`, passed `&mut open` to the window and then overwrote `self.settings_open = open` at the end, discarding the `false` that the in-panel X button had written during the closure. Fixed by `self.settings_open = open && self.settings_open`. The window also uses `.max_height` correctly now: an earlier `set_width`/`max_height` combination squeezed the window to a short box with a ribbon scrollbar and clipped rows (visible in the first settings screenshot); the window is 404 px wide and 660 px tall with the scroll area sized to show the theme list and actions.
- **Icons too small.** Toolbar/icon buttons were 28 px with 15–16 px glyphs and secondary-coloured. Defaults are now 32 px buttons with 19 px glyphs (17–18 px in dense contexts), toolbar buttons 34 px wide, tab close 24 px; `widgets::phosphor` scales every icon font size through `fonts::fs`. Font stack and chrome were re-checked in screenshots (toolbar crop shows the icons clearly larger and darker).
- **Fonts could not be chosen, nor font sizes set.** Settings previously exposed "Body typeface: Serif/Sans" but no Explicit font list, and the only size controls were document size, reading width and source editor size; the *interface* text size was fixed. Now: `TypographySettings::doc_font` is a three-way `DocFont` (Spectral serif, Fira Sans sans, IBM Plex Mono mono) used for body, headings, bold/italic faces and inline editors; document size (13–26 px), reading width and source editor size remain; plus **Interface scale** 80–130% (steppers, applied through `fonts::fs` in chrome, `Metrics::scaled` for control heights and panel sizes, and egui text styles) and **Interface density** (Compact / Regular / Roomy) that scales toolbar/control heights and padding via `Theme::chrome_scale`. The interface scale demo at 125% (`docs/screenshots/light-scale-125.png`) shows larger labels, icons and controls without overlap; the mono typeface demo shows the whole document in IBM Plex Mono (`light-mono-typeface.png`).
- **Contrast in the default light theme.** Buttons and controls were defined by 1.4:1 borders and muted icons. Light palette updated: `border_strong` `#D2CBBC → #948A76` (3.0:1 on panel), `text_tertiary` `#918A7E → #6F685C` (4.9:1), `text_secondary` `#696259 → #564F46` (7.2:1), `accent` `#B5542F → #AB4C28` (5.5:1 with white text), hover/active slightly deeper; dark theme tertiary raised to `#8D8579` (4.8:1) and `border_strong` to `#635A4E`. Secondary buttons now have a visible outline; chips, segmented-control tracks and steppers carry 1 px strong outlines; menu labels use `text_primary`; toolbar separators use `border_strong`; the status bar "Untitled" label replaced the redundant "Unsaved · Unsaved document".
- **Toolbars too tight; make it configurable.** Toolbar height 36 → 44 px, `item_spacing.x` 1 → 3 px, group padding 8 → 12 px, separators 9 → 15 px wide; tab bar 42 px with 32 px tabs; status bar 26 → 28 px. In addition to the Appearance controls above, Settings → Workspace carries the existing toolbar visibility/position/group switches and the new Interface density. Screenshots at compact and roomy densities confirm the chrome changes (`crop` checks during development; default 100% in the shipped shots).
- **Themes: common sets and bring-your-own.** New `themes.rs`: a `ThemeSpec` (nine colours) derives the full palette and syntax palette. Seven sets ship: LiltMD (default), Solarized, Gruvbox, Nord, Catppuccin, Tokyo Night, GitHub, each with light and dark variants and a pair of preview swatches in the picker. Users drop JSON files into `<data dir>/themes/` (auto-created); Settings lists them, can reload, can save the current colours as a spec file, and can open the folder in the OS file manager. `--theme-family <id>` and `--theme-family custom:<name>` drive it from the CLI. Verified in screenshots for Gruvbox dark, Solarized light, Nord dark, Catppuccin light (`docs/screenshots/theme-*.png`); 6 unit tests cover spec validation, palette derivation, on-accent contrast, custom file round-trips, invalid-file errors and family listing.
- **Widget ids in repeated settings rows.** Adding a second "Compact" segmented option (Interface density) triggered egui's red "First use of widget ID" warning because `setting_row` created a child `Ui` without an id salt. Rows now use `.id_salt(("liltmd-setting-row", label))`; warning gone in the re-captured settings screenshot.
- Older settings files used a `serif_body` flag. When `doc_font` replaced it, `TypographySettings` continued to load those files by ignoring the old flag. If `doc_font` is absent, the typeface defaults to `DocFont::Serif`.

**Regression checks after the round:** clippy `-D warnings`, fmt, 141 tests (16 app incl. 6 theme tests), release build, and all light/dark screenshots re-captured. The accessibility section of `docs/DESIGN.md` now cites the measured contrast ratios.

## Engineering bug hunt and performance review

Find treated a disconnected worker like an empty queue, so a failed worker could leave the panel searching indefinitely. The app now reports the failure and starts a fresh worker on the next query. A regression test disconnects the worker; another edits the document during a pending search and checks navigation, Replace All and undo.

The benchmark could start editing before a large file's first parse finished. It now waits for that parse and every subsequent edit result. The [paired comparison](PERFORMANCE.md#37-background-parsing-and-bounded-layout) reports UI time separately from the time it takes the UI to accept a background result.

A second testing round used a new scripted-input harness (`--keys`, `--click`, plus `LILTMD_TYPE`/`LILTMD_KEYS` environment fallbacks) that injects real egui key, text and pointer events into the running binary, so multi-step interactions could be exercised and screenshotted without a human at the keyboard. What it found:

### Bugs fixed

1. **Clicking a rendered paragraph did not keep it editable.** The click that starts inline editing is processed in the same frame as the edit is created; the “clicked outside the editor closes it” check saw the same click and immediately closed the edit again (only a click that happened to land inside the freshly painted bounds survived. The demo states had masked this by creating the edit before the click). Fixed by only running the outside-click check once the editor was actually painted this frame (`editor_rect_this_frame.is_some()`). Scripted test: click the first paragraph, type. The text lands at the clicked caret (`e1-click-para.png`, `e2-click-mid.png`).
2. **Click-to-caret on styled text with hidden markers was wrong.** With markers hidden the rendered galley text is shorter than the Markdown buffer (markers removed, inline math substituted), so a clicked character index was applied as if it were a buffer index. Added `rich::inline_job_mapped`, which rebuilds the same job with a visible-character → source-byte map, and used it in the leaf click handler. Clicking at "Markdown" now puts the caret exactly there and typing inserts in place.
3. **The slash menu could not be used from the keyboard.** Arrow keys were consumed after the inline `TextEdit` had already processed the frame's events (moving the caret instead of the menu selection), and Enter inserted a newline into the block before the menu's handler ran, which changed the query to contain `\n`, closed the menu without executing, and on the old code fell into the unsafe slicing path. Slash keys are now consumed before the scroll area renders, so arrows move the selection and Enter chooses the highlighted command.
4. **Slash command execution was unsound.** The “remove `/query`” step sliced the edit buffer with `&buffer[start..start+1] == "/"` and `char_to_byte(buffer, last_caret)` without clamping to char boundaries or to the block content; `last_caret` could be stale from a previous block or the newline the TextEdit inserted, producing out-of-bounds or non-boundary panics (the reported crash). Extraction into the pure `slash_query_removal_range` helper made it testable; it now clamps to length and boundaries, requires a real `/` byte, and removes to the end of the line. `apply_slash_action` was rewritten to map commands to the block where the slash was typed (previously heading/list conversions guessed “first empty paragraph”, which broke with a typed query or on an empty document), to replace an empty paragraph in place instead of always appending, and to reopen the inline editor on converted headings/paragraphs so typing continues. Unit tests cover every action on an empty and non-empty document, undo, stale indices, multibyte text and all filter queries.
5. **The slash query was lost while typing or on pasted text.** The menu only opened when the buffer was exactly `/` with the caret at its end, so typing quickly or pasting `/heading 2` never opened it; it now opens whenever the current line starts with `/` (up to 40 chars), computes the query from the slash to the caret, and survives the caret moving on that line.
6. **`/code` and `/math` produced an empty block you could not type into.** The code/math editor was never opened after insertion, clicks on code cards were not wired to the code editor at all (`find_leaf` only matched paragraphs/headings), and the freshly opened editor was closed by the outside-click check before it had focus. `/code` + Enter + typing now fills the block (`t9.png`), and clicking an existing code card opens it for editing (`crop-et2-code.png`).
7. **Undoing to an empty document left a dead hint.** When the last character or whole document was undone, the inline edit closed and the empty state was a clickable-only placeholder. An empty document now always has a live synthetic edit, so typing works straight after undo/redo to empty (`x1.png`).
8. **The slash conversion reopened the editor and then dropped it in the same frame** (the reopened edit was stored on the document while the frame held a local taken view; the slot was overwritten at the end of the frame). The slash handler now lifts the reopened edit into the frame slot.
9. **Some minor robustness fixes from the same harness:** a block would be sent to the inline editor even when its kind is not inline-editable (guarded); `CodeEdit` outside-click closing ignores clicks before first paint; the block handle hover no longer triggers code editing; the Visual and Preview text mirrors are now `Arc<String>` so the per-frame clone is a refcount bump rather than an O(n) copy.
10. **Math parser recursion depth.** A fuzz-style corpus in `liltmd-render` showed `\frac{` nested hundreds deep or `\left(` repeated could recurse proportionally to input length. A `MAX_DEPTH` of 64 now bounds recursion; deeper input is consumed iteratively without building nodes. 200+ random token soups and deeply nested inputs are covered in tests for both math and Mermaid.

### Performance review (post-fix release benchmarks)

Re-ran `scripts/bench.ps1` on the release build (numbers in `docs/PERFORMANCE.md`):
- 160 KB / 4,305-line document: WYSIWYG p50 1.83 / p90 4.57 / p99 9.99 ms; Reading 1.10 / 4.26 / 5.76 ms; Source 10.94 / 14.38 / 28.14 ms; Split 13.04 / 17.01 / 25.00 ms. Edit→preview p95 3.3–4.0 ms. The worst frame remains frame 0 in every run.
- 1.6 MB / 43,041-line document: WYSIWYG p50 8.69 / p90 13.10 / p99 14.97 ms; Reading 2.43 / 6.09 / 8.21 ms; edit→preview p95 74–81 ms via the background parse worker. WYSIWYG p99 improved from 17.3 to 15.0 ms and p50 from 10.6 to 8.7 ms after the cache fixes below.

Performance work done:
- **Code-highlight cache entries are `Arc<Vec<HighlightedLine>>`** instead of owned vectors cloned on every render; a cached highlight is now a refcount bump.
- **Off-screen block height estimates are cached** instead of re-estimated every frame; in particular math blocks (whose estimate lays out the formula) are measured once per layout rather than on every frame while scrolling past them.
- **Height caches invalidate on a layout fingerprint** (`rich::layout_key`: parsed revision, document font size, reading width, density, typeface, column width) rather than only on the parse revision, so changing typography or resizing the pane now re-measures instead of using stale heights.
- The Visual and Preview document-text mirrors are `Arc<String>` (no per-frame O(n) copy).
- **The source editor caches its laid-out galley** across unchanged frames (keyed on text hash, wrap width, font size, parsed revision and theme). Idle and scrolling frames in Source/Split no longer rebuild the Markdown styling job, re-run inline parsing or re-lay-out the text; only frames where the text or layout actually changed pay for layout. `large-source` p50 dropped from 10.94 to 7.75 ms and `large-split` from 13.04 to 9.71 ms on the 160 KB benchmark; edit frames still pay the layout once per keystroke, so p90/p99 are unchanged (they are edit frames).
- At that point, Source and Split still laid out the whole document on edit frames. Every edit above 400 KB triggered a full background parse.

## Post-release review: editing while a parse is pending

Typing in a large file briefly stripped syntax colours and collapsed wrapped lines. In `pending_parse_keeps_source_styles_and_wrapping`, an unchanged paragraph shrank from 299 to 23 px while the worker ran. A screenshot taken after the parse missed the fault, so the test checks frames before, during, and after the edit.

Source now keeps the previous styles and wrap estimates for unchanged text. It shows the replacement immediately in the base style. A separate test caught a duplicated `é` when the visible range shifted across an edit. Preview and Visual use the text snapshot that matches their parsed byte ranges. Visual pauses actions such as table edits and task toggles until the document ID and revision match. The status bar waits 250 ms before showing **Parsing…**.

Two changes address the cost of editing large files:

- Source switches to a window of lines above 96 KiB or 1,200 lines. It no longer lays out the entire file in one `TextEdit` on every keystroke.
- Above 400,000 bytes, the worker can reuse a cached parse for simple edits within one top-level paragraph or a plain paragraph appended after a blank line. Other edits fall back to a full parse. `incremental_edits_match_full_parse_across_fixtures` compares results with a full parse. Smaller documents still parse synchronously.

The review also closed several editing gaps. Enter splits paragraphs and continues or exits lists. Table operations target the affected rows or cells, and headers and editors follow column alignment. Find highlights visible matches in Source and Preview. Settings now sizes itself to the viewport. Mermaid wraps labels and routes back edges around nodes. Math supports `\overset`, `\substack`, and basic array alignment and rules.

### Windows release measurements

The benchmark used to report 39 samples if it finished before the last background parse. It now waits for the final revision. All six reports from `pwsh scripts/bench.ps1 -SkipBuild` contained 40 samples.

For the table, we ran `target/release/liltmd.exe --bench --open <file> --preset <preset>` five times per case, reversing the order each round. We used both generated files in `scripts/bench-data/` and included Source and Split on the larger file. All 40 runs exited successfully. Each reported 85 UI frames, 40 edits, and exactly 40 added bytes. Values are the median of each run's percentile in milliseconds, with the minimum and maximum in parentheses.

| Lines | Preset | UI frame p90 (ms) | Edit to accepted parse p95 (ms) |
| ---: | --- | ---: | ---: |
| 4,305 | WYSIWYG | 4.56 (4.47–5.92) | 3.38 (3.28–5.47) |
| 4,305 | Source | 4.40 (4.33–4.94) | 3.93 (3.44–4.06) |
| 4,305 | Reading | 4.20 (4.12–5.07) | 4.02 (3.80–4.85) |
| 4,305 | Split | 4.97 (4.90–5.45) | 3.85 (3.71–4.65) |
| 43,041 | WYSIWYG | 10.83 (10.29–12.31) | 23.71 (15.37–24.35) |
| 43,041 | Source | 9.40 (9.17–10.08) | 10.87 (10.69–28.33) |
| 43,041 | Reading | 4.82 (4.62–5.22) | 14.91 (14.48–15.77) |
| 43,041 | Split | 12.67 (11.20–13.59) | 24.12 (23.19–24.86) |

`--bench` appends one `x` at a time and waits for each parse. The timer includes the wait for `poll_background` to accept worker results. It does not measure keystroke-to-screen latency, bursts of typing, or large pastes. Frame time covers the app's UI callback, not GPU presentation.

System CPU use averaged 10.8–15.1% per round on 16 cores with 32 logical processors. In a separate 2.41 s Split run on the larger file, the main thread used 1.72 CPU seconds and `liltmd-parse` used 0.22, including startup. Most CPU work was on the main thread. The counters do not explain the variation in Source latency, so these results describe this build rather than establish a speedup over the release.

## Post-release review: Preview focus and copying

In a split, the editor could still receive keystrokes while the user dragged across Preview. Preview now takes focus on pointer press, before the drag starts. Source releases keyboard focus, and Visual closes its editing controls so Enter cannot run a pending slash command. Preview blocks edits without clearing the document's undo history.

The toolbar now shows **Select text to copy** in place of editing controls. Keeping its height fixed prevents the text from moving under the pointer. In Focus mode, F11 shows the active document pane without a toolbar or badge.

The drag tests check that egui emits `CopyText` with `café` and leaves the Markdown unchanged. They cover a formatted paragraph, a heading, a table cell, fenced code, and front matter. They do not test pasting into another application. The Source select-all test now activates Source before it requests focus. It still verifies that typing replaces the entire document for both 2 and 1,300 lines.

The first Windows screenshot showed Visual active because capture defaults to frame 12 and `--click` starts at frame 30. With `--click 1020,360 --frames 55`, both the dark WYSIWYG and light Split screenshots showed the active **Preview · Read-only** tab and the copy hint.

## Preview and Focus mode polish

The toolbar showed the workspace preset name **WYSIWYG** even when Preview had focus. The button now reads **Layout**, and the menu still marks the active preset. Preview shows task status with static circles instead of the Visual editor's clickable checkboxes. Visual Focus mode hides block drag handles, gutter highlights and the floating selection toolbar.

The outline painted its background over the entire sidebar, hiding **Outline** and **Find**. It now paints only the space below the header. Scroll sync also moved the first block from 26 points below the top to 8. It now returns to offset zero at the start of the first block and preserves progress within tall blocks.

Five regression tests reproduced these issues before the fixes. The Windows workspace run passed all 251 tests. We checked dark Visual/Preview and light Source/Preview splits after clicking Preview, plus dark Writing and light Reading in Focus mode. These checks verify the controls and layout, not whether first-time users understand the distinction without guidance.

The first screenshot review could not distinguish reading from writing in Focus mode. The split toolbar now names **Preview active** beside the copy hint. Entering Focus or switching document panes briefly shows the pane title and **Esc to exit Focus**. The cue does not take input or move the document.

All 252 workspace tests passed on Windows, including checks for cue expiry at two seconds and a fresh timer on pane changes. Release captures confirmed that clicking back into Visual restored editing controls, Esc restored the reading workspace, and the cue disappeared without leaving a badge. A second screenshot review identified the active pane and editability in both splits and both Focus entry views. It did not establish whether first-time users discover copying in Focus or recognize the mode after the cue disappears.

## Shared controls and screenshot timing

Phosphor's `HAMBURGER` draws a sandwich. The **Menu** button now uses `LIST`, which draws three horizontal lines. We opened the menu in both themes and refreshed all 30 [reference screenshots](screenshots/). Welcome and About now use the same folded ribbon as the window icon.

Selected controls and keyboard focus need separate cues. A selected segment or theme row keeps its tinted fill and outline when focus moves. A second ring outside the control marks focus. Tests check label contrast in the light and dark variants of every built-in theme.

Two bugs made the screenshots unreliable. Scripted Tab events arrived after egui had already handled focus for the frame. Also, capture could start before the last key or click. `raw_input_hook` now delivers keys before egui processes input, and capture waits for pending input. The regression test checks that focus reaches **Aa** and then **Word** before capture. On Welcome, two Tabs put the ring on **+** without a manual frame delay.

The `welcome` demo also opened a document, and stale edit state closed the `slash` demo menu during layout. The first now skips document setup. Visual clears stale state before starting the second demo.

## Post-release review: dialogs and recovery

The preset form restored a pre-edit copy on every repaint. It now retains the edited value and requests focus only on entry. Headless tests type across frames and check that replacing a saved layout requires confirmation.

**Save all** ignored write errors. A failed save now records the document ID and pending action so a retry can close the right tab or resume quitting. The regression test puts a directory at the destination file path to force a write failure. It checks that the backup survives the failure and disappears only after a successful retry.

Choosing **Decide later** left a draft on disk, but opening and closing the same file could delete it without an edit. The clean tab reused the draft's recovery key. Only **Restore** should claim an existing backup. A new tab uses a separate key if the original backup still exists.

The dark input border had only 2.19:1 contrast. A dedicated `input_border` token raises contrast without changing every separator. Screenshots also missed that switches had no accessible name or state. Widget tests now check the checkbox metadata that AccessKit receives.

The Settings test passed alone but sometimes compared a 23.4-point heading with an 18-point expectation in parallel runs. Another test could reset the shared scale after painting. Test builds now keep scale per thread. The test checks the heading against `18.0 * 1.3` instead of reading the scale again.

## Post-release review: editor interactions

Visual compared the pointer's screen position with block positions in the document. Scrolling changed the gap under the pointer. The insertion line and the move now use the same gap between rendered blocks. A regression test scrolls past 60 paragraphs, checks the marker against the gap, then checks the document before and after Undo.

Source used the height of a logical line for the caret highlight. On a long wrapped line, the tint covered several rows. Both Source paths now use the caret rectangle. The windowed editor also keeps the original press as the selection anchor when the pointer crosses the drag threshold.

egui uses `selection.stroke` to colour selected letters. Using the caret colour gave only 3.66:1 contrast in LiltMD Light. Tests now check both the letters against the selection and the selection against the editor background in every built-in theme.

## Large document rendering

The outline submitted all 502 labels in a 260-point test panel. It now caches wrapped row heights and draws the visible rows plus a small margin. The regression test checks the paint count, clicks a heading below wrapped text and scrolls to the final heading.

Source measured the entire document before displaying a small window. It now estimates offscreen line heights using glyph widths for tabs and non-ASCII text. The 10-point jump margin exposed an extra line above the measured range, so a heavily wrapped line could push the destination down. The regression test checks the destination's screen position on both the jump frame and the next frame. Scrollbar proportions can still change as estimates become exact.

Visual and Preview repeatedly laid out every cell of an unchanged table. They now retain up to 16 sets of numeric measurements and draw visible rows. Visual keeps the active editor alive even when its row scrolls out of view. A cache keyed by byte offset evicted a different tab's table at the same position. Keying by content and layout settings instead reduced the switch-back test from 24 cell measurements to zero. See [the release comparison](PERFORMANCE.md#32-large-document-viewport-comparison) for timings and limits.

Renaming `fn old()` to `fn new()` left Preview showing `fn old()` because the highlight cache checked only the byte range and language. Source, Visual and Preview now check the exact code and language. The regression test inspects painted text after the edit, verifies that the next frame builds no code job, and checks theme, wrapping and search changes. See [the code layout comparison](PERFORMANCE.md#33-reusing-code-layouts).

Reusing a code layout helped later frames but left the [first frame](PERFORMANCE.md#34-first-frame-of-a-large-code-block) above 300 ms on a large Rust block. Code cards now defer offscreen colors while retaining the full text. The highlighter keeps one checkpoint for edits near the last batch. It reuses the checkpoint only if the language and all preceding bytes match. A regression test changes `/*` to `//` and checks the color 150 lines later, including Unicode, CRLF and blank lines.

Opening screenshots missed a caret bug. Clicking near the top of the 2,000-line block and typing appended text at the end because the Visual editor discarded the click position. It now maps the rendered character back to the buffer before focusing the editor. The click-and-type test checks insertion after a blank line and Unicode text, preserving every CRLF.

While a background parse was pending, Visual and Preview used the same byte offset to cache two versions of a code block. Each pane replaced the other's highlighting every frame. Preview now uses a separate cache for the older version of the active block. The panes share the cache again when their revisions match. The split-view test checks both rendered versions and types again after Preview catches up.

The trailing-paragraph benchmark missed a cost inside the active code editor. Even with egui's paragraph cache, a local edit near the bottom of the Rust fixture built 30,020 style sections twice. For blocks with at least 64 line breaks, Visual now caches eight-line layouts separately from Preview. Comparing the incoming parser state and scope stack prevents an edit such as `/*` from leaving stale colors below it. The [typing benchmark](PERFORMANCE.md#36-typing-inside-a-large-code-block) checks the document and caret on every edit.

The benchmark runner could print a previous report when a run exited without writing a new one. It now requests a unique file for each run and checks the work counts before publishing the report.

## Release checks for 0.2.0

An older Windows installer could overwrite a later choice of Markdown editor on uninstall. Repairs now preserve the original handler. Uninstall restores it only if the extension still points to LiltMD.

Two CI runs stopped on punctuation in a Rust doc comment before packaging began. The local Rust checks missed it. Before tagging, run the public-copy check from `ci.yml`, extract the notes with `python scripts/release_notes.py <version>` and check the version of the executable inside the portable ZIP. CI passes the Cargo version to packaging scripts, so a successful CI build alone cannot catch stale local defaults.

The [release workflow](https://github.com/mokargas/liltmd/actions/runs/52052527845) published six packages for Windows x64, macOS arm64 and Linux x64. All six downloads matched `SHA256SUMS`. This verified the artifacts, not installation or file associations on each OS.

The original autofocus check covered only Visual. A Windows run with `--demo newdoc --preset source --type "Source accepts typing without a click."` also showed the injected text on line 1 of the new Source tab without a click.

After 0.2.0 shipped, the Windows licence screen still showed the old project name. Setup displays and installs the root `LICENSE` file, so we corrected the contributor name there.

## Selection in split views

Preview copied the right text after Shift+Right, but the other pane still highlighted the original drag. The mirror now follows keyboard changes as well as pointer movement. Inactive Visual tables also receive the highlight without enabling cell editing. Interaction tests compare copied text and painted characters in both directions, including repeated words, links, code and table cells.

Desktop captures also exposed a mismatch when the window lost focus. Mirrored selections now follow the editor that owns the selection, just as egui paints it, even when another window is active.

Selecting `café` after a blank code line or a CRLF in raw HTML highlighted only `caf` in the other pane. Code cards now map blank-line padding to zero source bytes and each displayed newline to the full line ending. Raw cards preserve both characters of a CRLF. The interaction tests check the highlighted characters on every row.

## Find and Replace focus outline

The Find input showed two outlines and a clipped top edge when it had focus in the sidebar. The field painted its normal border and `focus_ring` then painted a second stroke outside the frame, which met the scroll area clipping rect. Input fields now paint one stroke inside the field: `accent_text` at 1.5 points when focused, `input_border` at 1 point otherwise. The field keeps the same size in both states. A headless test checks the single stroke, its inside placement and unchanged size in both states.

## Overflowing document tabs

The tab strip could consume the space needed for global controls, and switching to an offscreen document left its tab hidden. The strip now reserves the controls' width and scrolls to the active tab when the selection or tab count changes. Headless tests cover switching documents and fitting the menus and controls at normal and maximum scale.

## Find navigation and shortcut labels

The Find field always advanced on Enter, even with Shift held. It now checks Shift+Enter first and keeps focus after either shortcut. A three-match test checks both wrap directions and the next keystroke.

Shortcut labels showed Ctrl on macOS. They now follow egui's platform setting. The bundled fonts lack some Mac modifier symbols, so the app uses names such as Cmd and Option when system fonts cannot supply the glyphs.

## Document tabs and Settings

Menus and document tabs competed for the same width. Each now has a separate row. The tab overflow test checks both rows at several widths, including 680 px at 130% scale and Roomy density.

Settings let Tab reach the background menus and Ctrl+N create a document. The modal now receives input before the editors can consume it. Restoring focus on the closing frame failed because egui still treated the editor as a background widget on the next frame. The app now restores focus after the editor registers on the first frame without Settings. The keyboard test checks that typing leaves the document unchanged while Settings is open and resumes after Escape.

Opening About used to close Settings and clear its category. About now uses a second modal above Settings. The regression test checks that Escape, the close button and an outside click return to Updates with its feedback intact.

Manual update results stay visible in Settings instead of disappearing with a toast.

## Remaining limitations and follow-ups

- Edits across blocks or changes to fence structure can still require a full parse. On large files, Preview and Visual can lag until the worker catches up.
- Windowed Source handles committed IME text but does not display in-progress composition or support triple-click line selection.
- Scroll anchors now track positions inside tall blocks. Different wrapping and block heights can still cause drift between panes.
- Mermaid layout remains approximate. Unsupported diagram types show a raw-source card. The math renderer supports a subset of LaTeX, not arbitrary macros or font families.
- The [manual QA checklist](TESTING.md#7-manual-qa-checklist) still needs a pass on each supported OS. Headless tests and light and dark captures cover dialog behaviour and layout, but not native file pickers, crash and relaunch, or screen reader announcements.
- Check installation and file associations on each platform using the [packaging guide](PACKAGING.md).
