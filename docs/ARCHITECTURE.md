# LiltMD Architecture

This document describes how LiltMD is put together: the crates, the document model and edit protocol, how views stay in sync, how rendering works, and how persistence, recovery and background work are handled.

## 1. Crate overview

```
liltmd-app  (binary `liltmd`, eframe + wgpu)
 ├── liltmd-core    (pure Rust engine, no UI dependencies)
 └── liltmd-render  (egui painter renderers for math and Mermaid)
```

| Crate | Depends on | Purpose |
| --- | --- | --- |
| `liltmd-core` | `ropey`, `comrak`, `pulldown-cmark`, `syntect`, `regex`, `serde`, `serde_json`, `thiserror`, `dirs` | Authoritative document buffer, transactions, undo/redo, Markdown block model, inline spans, targeted edit operations, search/replace, highlighting, atomic file IO, crash-recovery store, document statistics. |
| `liltmd-render` | `egui` only | Native LaTeX math typesetter (`math.rs`) and Mermaid diagram layout/painter (`mermaid.rs`, `mermaid/`), with shared font-probe LRU layout caches (`cache.rs`). |
| `liltmd-app` | `eframe`, `egui_dock`, `egui-phosphor`, `egui_extras`, `rfd`, `image`, `syntect`, `pulldown-cmark`, `serde`, `serde_json`, `dirs`, `crossbeam-channel`, `log`, `env_logger`, plus the two crates above | Window, design system, docking workspace, document tabs, the Source / Visual / Preview views, outline, find, settings, automation/benchmark CLI. |

The engine is deliberately independent of egui so it can be tested headlessly (`cargo test -p liltmd-core` runs in well under a second) and reused by other front ends.

## 2. The document model and edit protocol (`liltmd-core`)

### 2.1 `Document`: the single source of truth

`Document` (`document.rs`) stores the exact Markdown text in a `ropey::Rope`. Nothing in the application re-renders or re-serialises the document; the only way text changes is:

```rust
doc.apply(Transaction { label, edits: Vec<TextEdit>, merge_key })? -> revision
```

`TextEdit { start, end, text }` replaces the UTF-8 byte range `start..end` with `text`, in pre-transaction coordinates. `Transaction::normalize(len)` sorts edits and rejects out-of-bounds or overlapping ones; `Document::apply` additionally verifies every offset lies on a rope character boundary and is **atomic**: on error nothing has changed.

Before applying, `Document` computes the exact inverse edits (`HistoryEntry::inverse_for`). Undo replays the inverse from the end of the document backwards, redo replays the forward edits; both push a new revision and a revision-log entry. Undo depth is capped at 10,000 entries.

### 2.2 Undo coalescing

`apply` increments a logical clock (`clock_ms`; one tick per applied transaction, advanced manually in tests to exercise expiry). If a transaction carries `merge_key`:

- `"typing"` merges single-character pure insertions that extend the previous one at the same logical position;
- `"backspace"` / `"delete"` merges adjacent pure single-character deletions;

provided the previous undo entry has the same key and the clock difference is within the merge window (1200 ticks). Large pastes, multi-character replacements, structural edits and formatting toggles carry no merge key and are always separate undo steps.

### 2.3 Revision log and incremental view updates

Every applied transaction (and undo/redo replay) appends `(revision, edits)` to a ring buffer of 512 entries. A view that mirrors the document text asks `doc.changes_since(view_revision)`:

- `Some(edits)`: replay each edit in order onto the mirror (cheap, local);
- `None`: the view is too far behind (> 512 revisions) and rebuilds from the rope via `doc.write_to(&mut String)`.

Source replays edits to keep its mirror current. Preview and Visual read parsed blocks from the matching `OpenDoc::parsed_text` snapshot. An active Visual editor keeps a separate buffer for the content being edited.

`Transaction::minimal_diff(old, new)` computes the smallest single splice turning one string into another (used by text editors that hand back a replaced buffer). It trims common prefix/suffix on byte boundaries and never splits a UTF-8 sequence. `Transaction::apply_to_string` / `apply_edits_to_string` are the string equivalents used by tests and pure edit functions.

### 2.4 Block model (`markdown.rs`)

`parse_markdown(text)` runs `comrak` with CommonMark + GFM tables, task lists, strikethrough, autolinks, footnotes, inline and block dollar math, YAML front matter, plus `leave_footnote_definitions` and `leave_link_reference_definitions`. It converts the AST into a source-preserving tree of `Block`s where every construct carries **byte ranges into the original text**:

- `Paragraph { content }`, `Heading { level, setext, marker, content, closing }`
- `CodeBlock { fenced, info, info_range, fence, content }` and `MathBlock { content, fence }`
- `BlockQuote { children }`, `List(ListBlock { ordered, start, tight, items: Vec<ListItem { marker, content_start, task, checkbox, children }> })`
- `Table(TableBlock { alignments, header, delimiter, rows })` with per-cell content ranges computed by a backslash-aware row splitter
- `ThematicBreak`, `HtmlBlock { content }`, `FootnoteDef { label, marker, children }`, `FrontMatter(FrontMatter { format, range, content, entries })`, `Unknown { raw }`

Top-level block ranges are whole-line ranges: first line start to last line content end (line endings excluded). ATX heading content is recomputed from the source line because comrak's `sourcepos` columns are unreliable on non-ASCII lines. The document outline (`Vec<Heading>`) carries level, plain-text label, content range, 0-based line and a unique GitHub-style anchor. Link reference definitions are collected into `ParsedDoc::link_refs`.

Link reference definitions are metadata, not blocks; they are not emitted as blocks and are not rendered.

`ParsedDoc` also stores `lines` (line start byte offsets) so views can map byte offsets to lines cheaply.

### 2.5 Inline spans (`inline.rs`)

`parse_inlines(text, range)` runs `pulldown-cmark` with offset iteration over a slice and returns absolute byte-range spans for `Strong`, `Emphasis`, `Strikethrough`, `Code`, `Link { dest, title }`, `Image`, `InlineMath`, `DisplayMath`, `FootnoteRef`, `Html`, `Text`, and line breaks. These drive:

- the source editor's per-block styling (dimmed markers, bold/italic monospace faces, code/string colour, link underline);
- the rich renderer's inline job builder (real bold/italic faces, hidden or dimmed markers, Unicode substitution for simple inline math);
- click-to-caret mapping when clicking rendered text to start inline editing.

`toggle_inline_marker(text, range, marker)` implements context-aware toggling: unwrap when the selection is wrapped or includes the markers, otherwise wrap while keeping surrounding whitespace outside; an empty selection inserts `marker+marker`.

### 2.6 Targeted edit operations (`edit.rs`)

Most functions are pure (`(text, parsed) -> Option<Transaction>`) and preserve untouched Markdown; `structural_enter` returns `StructuralEnter { tx, caret, synthetic }`:

| Operation | Behaviour |
| --- | --- |
| `set_heading_level` | Rewrites only the ATX marker prefix (and closing hashes), converts setext headings, or prefixes a paragraph. |
| `set_block_prefix` | Converts paragraphs/headings/quotes/lists between paragraph, bullet, ordered, task and quote by editing only prefixes/markers. List marker length changes also re-indent continuation and nested lines so structure is preserved. |
| `delete_block`, `duplicate_block`, `move_block` | Remove a block plus its blank-line separator, duplicate below, or move by splicing whole-block chunks (`block_chunks` gives start..next-start ranges). |
| `structural_enter`, `structural_enter_selected` | Split paragraphs and headings, or continue/exit list items, on Enter; optionally replace a non-empty selection in the same transaction. |
| `set_task_state`, `set_code_language`, `set_code_content` | Edit only the `[ ]`/`[x]` glyph, the fence info string, or the fenced content range. |
| `table_set_cell`, `table_insert_row`, `table_delete_row`, `table_insert_column`, `table_delete_column`, `table_set_alignment`, `table_cycle_alignment` | Cell edits touch only the cell content range. Row edits touch the row line. Column edits touch each row's cell range, and alignment edits replace only the delimiter row with padded alignment markers. |
| `toggle_inline`, `insert_link`, `insert_image` | Smallest splice wrapping/replacing the selection. |

`search.rs` provides `find_matches`, `replacement_for`, `replace_all` (regex with capture expansion, case sensitivity, whole-word, literal escaping), `next_match`/`prev_match` with wrap-around.

### 2.7 Syntax highlighting (`highlight.rs`)

`syntect` grammars are loaded once (`SyntaxSet::load_defaults_newlines`). `highlight_code(code, lang)` resolves aliases (`rs`, `ts`, `py`, …), parses line by line with a persistent `ParseState`, applies scope ops to a `ScopeStack`, and maps the innermost meaningful scope onto a palette-agnostic `TokenKind` (`Comment`, `String`, `Keyword`, `Number`, `Function`, `Type`, `Constant`, `Variable`, `Operator`, `Punctuation`, `Tag`, `Attribute`, `Heading`, `Plain`). Punctuation-only scopes defer to the enclosing construct so string quotes stay string-coloured and comment markers stay comment-coloured. Unknown languages fall back to plain text. Every line's spans reconstruct the original line.

## 3. Application architecture (`liltmd-app`)

### 3.1 State

`LiltMdApp` (`app.rs`) owns:

- `paths: AppPaths`, `cfg: Config`, `theme: Theme`, `custom_themes: Vec<ThemeSpec>`, `theme_load_errors`;
- `docs: Vec<OpenDoc>`, `active: usize`;
- `dock: DockState<Pane>` and `sync: SyncState`;
- `parse_service: ParseService`, `snapshots: SnapshotService`, `recovery: RecoveryStore`;
- chrome flags (`sidebar_visible`, `sidebar_tab`, `toolbar_visible`, `status_bar_visible`, `focus_mode`);
- `search: SearchUiState`, `modal: Option<Modal>`, `recovery_prompts`, `toasts`;
- `automation: Option<Automation>` for scripted screenshot/benchmark runs.

`OpenDoc` (`doc.rs`) groups the `Document` with its cached `Arc<ParsedDoc>` + revision, `DocStats`, per-view state (`SourceState`, `VisualState`, `PreviewState`), recovery key, external-change state and snapshot timestamps. When a document is switched or a preset changes, `sync.reset(...)` resets scroll synchronization.

`OpenDoc::refresh_parse` parses documents up to `SYNC_PARSE_LIMIT` (96 KiB) synchronously. Larger files open with their source available while `ParseService` builds the first block model and statistics from a copy-on-write `TextSnapshot`. The worker coalesces requests per document and converts the snapshot to a string off the UI thread. It keeps the previous parse and text for `parse_markdown_incremental`, which falls back to a full parse when it cannot safely reuse blocks.

`OpenDoc::accept_parse` accepts a result only if the document ID matches and the revision is both current and newer than the cached parse. Search uses the current document text even when the parse lags behind.

### 3.2 Frame composition (`app_ui.rs`)

`eframe::App::ui` performs, in order:

1. theme resolution (`match cfg.theme { System => ctx.system_theme(), … }`) and global style application on change;
2. `poll_background`: apply parse results, request parses for pending revisions, poll external file changes for dirty or already-bannered documents (~1 Hz), queue recovery snapshots for changed dirty documents (at most once per 1.2 s per document), flush debounced config save (~0.8 s);
3. automation setup (demo content/state on frame 0) and scripted input injection;
4. keyboard shortcuts (suppressed while a modal or the recovery prompt is open);
5. file drag-and-drop (`InputState::raw.dropped_files`);
6. close-request handling (cancel close and show “Save changes before quitting?” when dirty);
7. panels: in normal mode: menu bar (36 px), document tabs (42 px when documents are open), toolbar (44 px, top or bottom), bottom status bar (28 px), left sidebar (resizable, outline/find), central `egui_dock` area; in focus mode a single full-window pane with a floating “Distraction-free · Esc” hint;
8. overlays: Settings, Shortcuts and About windows, then `app_ui/modals.rs` for document confirmations, save failures, preset forms and recovery, then toasts;
9. automation capture/benchmark/exit logic and frame-time recording.

Panels are ordered so the tab bar sits above the toolbar and the status bar reserves its space before the dock area fills the rest.

### 3.3 Dockable workspace (`workspace.rs`)

`Pane` is `Source | Visual | Preview | Outline | Find`. The dock is an `egui_dock::DockState<Pane>` with serde. Built-in presets:

| Preset | Layout | Chrome |
| --- | --- | --- |
| Default | Visual | Sidebar (outline), toolbar, status bar |
| Source | Source | same |
| Split | Source │ Preview (50/50) | same |
| WYSIWYG | Visual │ Preview (56/44) | same |
| Writing | Visual | same |
| Reading | Preview | sidebar hidden |

Custom presets store serialized `DockState` values in `Config::custom_presets`. The last layout is persisted in `Config::last_layout`; on startup it is restored when it deserializes to a non-empty dock (unless `active_preset` is `__none`), otherwise the active custom or built-in preset is used. Pane titles are the `TabViewer::title`; body rendering goes through `LiltMdApp::show_pane`. Panes can be dragged to re-dock, split, tabbed, closed (the X on each tab), or detached into a floating window (egui_dock's window surfaces), and resized via separators (1 px subtle line that turns accent on hover/drag). Adding a pane uses `open_pane` (focus if already open, otherwise push to focused leaf); the app menu toggles each pane.

`dock_style(theme)` derives every colour from the palette: editor-coloured tab bar, 32 px tabs with a subtle underline on the active tab, subtle separators, accent overlay highlights.

### 3.4 Views

#### Source (`views/source.rs`)

`show` syncs `SourceState::mirror` from the document. Small documents use a single `egui::TextEdit::multiline`. Above 96 KiB or 1,200 lines, Source switches to a custom windowed editor that measures and lays out only a window of lines around the viewport (24-line overscan) and estimates offscreen line heights. `build_markdown_job_range` styles Markdown inside monospace text:

- `CodeHighlighter` carries multiline syntax state through consecutive lines. `SourceState::code_cache` indexes blocks by content start byte and checks the source and language before reuse (keeping the last 64-line checkpoint when all preceding bytes match); `style_cache` is keyed by block index, text hash, style key and length, and `galley_cache` by text hash, wrap width, font size, parsed revision and dark mode;
- headings, list markers, task markers, blockquote prefixes, table pipes, frontmatter keys/values, horizontal rules, HTML and math use distinct token colours;
- inline spans get bold/italic monospace faces, dimmed markers, string-coloured inline code with a subtle background, underlined accent links and coloured math.

Source builds style runs per top-level block and appends them in document order. Edits become document transactions, with merge keys for consecutive typing or backspaces.

Line numbers are painted in a fixed gutter left of the text (digits derived from line count), coloured accent for the cursor line, which also gets a faint row tint. Wrap and line numbers are configurable (`TypographySettings`). The cursor and selection are converted from egui character indices to byte offsets; `SourceState::cursor` and `SourceState::selection` are used by commands.

For synchronized scrolling, the view keeps the last galley and its screen position, converts visible top/bottom pixel positions into character indices (`Galley::cursor_from_pos`), normalizes the top byte with `sync::anchor_for_byte` and reports the resulting `ScrollAnchor` when the scroll offset changed by more than 0.75 px and the change was not programmatic or caused by an edit. A pending target is mapped back with `sync::byte_for_anchor` and converted into a vertical scroll offset via `Galley::pos_from_cursor` using the previous frame's galley, with the content-to-screen relationship reconstructed from the last scroll offset and viewport.

#### Visual (`views/visual/`, `views/table_ui.rs`)

`VisualViewState` holds the active inline, code or table editor, menu and drag state, measured block positions, height and syntax caches, scroll offset and viewport.

Blocks render through the shared rich renderer (`rich.rs`) in `RenderMode::Visual`, virtualized by a top/bottom overscan of 900 px around the viewport, with heights cached per block start byte. Rendering each block records a `LeafHit { block, rect, galley }`; clicking a leaf finds its top-level block from the editable content anchor, maps the click with `Galley::cursor_from_pos` (or the visible-character map from `rich::inline_job_mapped` when markers are hidden, and `code_cursor` for code) and opens an `InlineEdit` or `CodeEdit`.

The block being edited is rendered by `rich::render_block_with(..., &mut InlineEditorHook)`: the hook replaces the static galley with a frameless, transparent `egui::TextEdit::multiline` styled by `rich::inline_job` (the same syntax-aware job as the static view, so bold/italic/code/links keep their appearance while markers stay visible and dimmed). The hook:

- requests focus until the editor reports it, and keeps the pending caret/selection in egui's `TextEditState` until then (egui ignores cursor state while unfocused);
- records selection character range and rectangle, caret position, and editor rectangle;
- detects a line starting with `/` at the caret to trigger the slash menu;
- closes on Escape.

After the frame, changes in the buffer are committed with `tx_for_buffer_diff` (mapped to document offsets through `content.start`), labelled “Edit text”/“Edit heading” with typing/backspace merge keys. After each commit the edit is re-validated against the fresh parse: a leaf at the same content start byte is refreshed, synthetic/list edits attempt a rebind via `try_rebind_inline_edit`, and otherwise it closes. Clicking outside the editor, toolbar and slash menu closes it. Only one edit surface is active at a time; block-menu actions clear the inline and code edit slots.

A floating toolbar appears above the selection (flipping below when near the top edge): Bold, Italic, Strikethrough, Inline code and Link. It calls the same marker toggling as the keyboard shortcuts, and the pending selection is restored once the editor is focused.

Clicking a code card opens `CodeEdit`. The editor maps the click back to a character in the original buffer, accounting for blank lines and CRLF. `commit_code_edit` applies the buffer diff relative to the block's content start. Math uses the same editor without syntax highlighting. Mermaid blocks render as diagrams.

Visual and Preview share highlighting for the same code revision. When Preview still shows the previous parse, it uses `CodeEdit::pending_preview` for that block. Otherwise the old and new text would replace each other at the same cache key. Code cards highlight through the visible rows in batches of 64 lines. A checkpoint is valid only if the language and all preceding bytes match.

**Tables** (`table_ui.rs`) are rendered with a measured grid: column widths come from cell content (with a minimum for editing) and are distributed to fill the column width. Clicking a cell sets `TableUiState::active_cell`, loads its raw text into a buffer and focuses an in-cell `TextEdit`; Tab/Enter moves to the next cell, Escape or clicking outside closes. Buffer edits commit as `table_set_cell`. While a cell is active, a contextual toolbar above the table offers insert row above/below, delete row, insert column left/right, delete column and left/center/right alignment, each producing the corresponding `liltmd_core::edit` transaction. Only one table is “live” at a time; other tables use scratch state so a click can activate them. Task checkboxes in read mode toggle via `set_task_state`; clicking a task checkbox does not open the inline editor.

**Slash menu**: typing `/` at line start (or pasting `/query`, up to 40 characters) opens a filtered list (label prefix/substring/keyword matching) anchored at the caret. Arrow keys move the selection, Enter or click executes, Escape closes. The list covers Text, Headings 1–4, Bullet/Numbered/Task lists, Quote, Code block, Table, Math block, Mermaid diagram, Divider, Image, Link and Footnote. Executing removes the `/query` text from the editing block first and then applies a block conversion to that block (reopening the editor for paragraphs/headings), replaces an empty paragraph with a snippet in place or inserts the snippet after the current block, and moves the synchronized scroll to the result.

**Block handles and menus**: hovering a block shows a faint accent tick in the left gutter and a `⋮⋮` handle; clicking the handle or right-clicking the block opens a menu (Turn into Paragraph/H1–H3/Bullet/Ordered/Task/Quote, Duplicate, Move up, Move down, Delete), each mapped to a pure edit transaction; an action that produces no transaction leaves the block unchanged. Dragging the handle draws an accent insertion line with a dot between blocks; releasing (or Alt+Up/Down on a focused handle) moves the block with `edit_ops::move_block`.

Empty documents show a click-to-write italic hint; clicking opens an `InlineEdit` with a synthetic empty block that adopts the first paragraph once text exists.

#### Preview (`views/preview.rs`)

Same column layout, virtualization (700 px overscan, cached estimated/measured heights per block start byte), and top-visible-block reporting as Visual. Blocks render through `rich.rs` in `RenderMode::Preview`. Standalone image paragraphs (`![alt](url)` alone) render as real images through `egui_extras` image loaders (`file://` URIs resolved relative to the document directory, `%20` decoded), centered and capped to the column width, with an italic caption for alt text; missing or remote images render as a labelled placeholder card. Code cards expose a Copy button. Heading levels 1–2 get a subtle rule underneath.

#### Outline (`views/outline.rs`)

Lists `parsed.outline` with indentation by level, dot/dash markers, active heading tracking against `SyncState::anchor_byte`, hover and active row backgrounds, and click-to-navigate (`sync.navigate_to(heading.content.start)` plus the source cursor/scroll target). The status bar shows the current heading.

### 3.5 Synchronized scrolling (`sync.rs`)

The shared anchor is a `ScrollAnchor { byte, fraction }`: the containing block's start byte plus progress through that block. Each scrolling view reports its top anchor via `SyncState::report_anchor`, which ignores duplicate reports and treats a report within 0.01 fraction (or the legacy 48-byte tolerance) of a target the view was told to scroll to as *following*, not driving, so views never echo or fight. `take_pending_target` stores the expected landing in `following`, and `arm_following` refines it after a programmatic scroll. A driving report queues a non-exact target for the other two views. Source converts targets with `byte_for_anchor` and `Galley::pos_from_cursor`; Visual and Preview convert them with `resolve_block_target` against cached block positions using the 8 px `SCROLL_PROBE`; the resulting frame is marked programmatic so it is not reported back. `navigate_to(byte)` queues an exact target for all three views (Source keeps the exact byte, block views scroll to the containing block start) and is used by outline navigation, search/replace, slash actions and block moves. `SyncState::enabled` defaults to on and can be toggled from the menu, the toolbar and Settings; it is reset when switching documents or presets.

### 3.6 Rich rendering (`rich.rs`)

A single engine used by Visual and Preview:

- `InlineBase { kind, size, color, bold, italic, line_height }` with constructors `body(theme, typo, quote)` and `heading(theme, typo, level)` derived from `TypographySettings` (document typeface, heading scale 1.95×/1.55×/1.28×/1.12×/1.0×/0.92×, density-dependent line height).
- `inline_job(text, content, theme, typo, base, wrap_width, hide_markers)` builds a `LayoutJob` from the block content using `inline::parse_inlines`: strong → bold face, emphasis → italic face, both → bold-italic face, strikethrough → strike + secondary colour, code → monospace medium + string colour + code background, links → accent + underline, images → accent italic, inline math → Unicode-substituted italic, footnote refs → small accent superscript. Delimiters are dimmed when markers are visible and hidden (removed from output) when `hide_markers` is true.
- `BaseKind::Document` uses `TypographySettings::doc_font` independently of `Config::ui_font`. For combined bold and italic text, Spectral uses Bold Italic, Fira Sans uses Medium Italic, and Geist and IBM Plex Mono use Bold. `BaseKind::Mono` keeps code in IBM Plex Mono.
- `latex_to_unicode` maps common LaTeX tokens, `^`/`_` groups to Unicode superscripts/subscripts for inline math in the flow of text; block math uses the full painter renderer.
- `render_block` handles paragraphs, headings, code cards (syntax-highlighted `LayoutJob`, language label, copy button in preview), Mermaid cards (via `liltmd-render`), math cards (via `liltmd-render`, centered), blockquotes (accent-tinted left bar, secondary text colour, recursive children with reduced width), lists (bullets with accent dots, ordered numbers, task checkboxes painted and togglable in Visual, recursive children), tables (natural column widths fitted to the column, header fill with rounded top corners, per-column alignment, horizontal hairlines, outer border), thematic breaks, raw HTML/unknown cards (labelled, never dropped), footnote definitions, and YAML front matter (a subtle card with monospace keys and values; format label from `FrontMatter::format`).
- `LeafEditor` is the injectable hook for the Visual view's inline editor; `render_block_with` substitutes it for the matching leaf.
- `estimate_block_height` and `block_gap` provide virtualization estimates and consistent vertical rhythm.

### 3.7 Commands (`commands.rs`)

Menu/toolbar/shortcut commands resolve the active block (visual editor block if editing, otherwise the source cursor's block) and apply pure engine transactions: heading levels, block prefixes, inline markers, links, snippet insertion (append a block with proper blank-line separation), image insertion via native dialog (path relativized to the document directory), footnote insertion (reference at cursor + definition at end). Heading and block-prefix commands that cannot convert the active block show an informational toast. `setup_demo` builds the deterministic documents and UI states used by `--demo`.

The entry points under `crates/liltmd-app/src` depend on how the user invokes the command:

| Input | Entry point |
| --- | --- |
| Toolbar | `show_toolbar` in `app_ui/toolbar.rs`. `ToolbarGroups` in `config.rs` controls group visibility. |
| App menu | `show_app_menu` in `app_ui/menu.rs` |
| Keyboard shortcut | `handle_shortcuts` in `app.rs` |
| Slash menu | `slash_commands` lists commands and `apply_slash_action` handles them in `views/visual/slash.rs`. |

### 3.8 File lifecycle, external changes and recovery (`doc.rs`, `files.rs`)

- **Loading:** `files::load_file` reads bytes, strips a UTF-8 BOM (remembered on the document), rejects UTF-16/binary/invalid UTF-8 with a descriptive error, and records a `DiskStamp { len, mtime_ms, hash }`.
- **Saving:** `files::atomic_save` writes `bom? + text` to a temp file in the destination directory (`.<name>.liltmd-<pid>-<n>.tmp`), calls `sync_all`, preserves Unix permissions, renames over the destination, best-effort fsyncs the directory on Unix and returns the new stamp. A failed write removes the temp file. On success the document is marked clean at its current revision, the title/path/recent list are updated and the recovery snapshot is removed.
- **External changes:** every ~900 ms, for documents with a path that are dirty or already showing an external banner, `check_external` compares metadata (len + mtime) and, if different, hashes the file. `OpenDoc::note_external_change` compares the hash to the in-memory text: identical → adopt stamp; otherwise clean documents get `ChangedOnDisk` (banner offering Reload/Dismiss), dirty documents get `Conflict` (Reload, discard mine / Save a copy… / Keep mine), missing files get `MissingOnDisk` (Save as… / Keep editing), and unreadable files are ignored. Banners are rendered above the dock area.
- **Save failures:** `save_document` cancels queued writes for the current snapshot key. On success, `OpenDoc::save_to` removes that snapshot before the app assigns the destination key. On failure the tab stays dirty, its existing backup remains, and the next snapshot poll can queue another write. `Modal::SaveFailed` retains the document ID, path, error and `AfterSave` action. A successful retry or **Save as…** keeps the document open, closes the requested tab or resumes **Save all**. **Cancel** abandons the pending action.
- **Crash recovery:** The UI queues metadata and a `TextSnapshot`. The `SnapshotService` worker converts the snapshot to text, serializes it and writes `<data>/recovery/<key>.json` atomically. Normal startup prunes clean snapshots and snapshots older than 14 days and offers drafts that still need recovery. **Restore** opens a dirty tab with its original backup. **Decide later** dismisses the list without deleting files. Discarding one or all drafts requires confirmation. If deletion fails, the draft stays in the list.
- **Snapshot ownership:** the default key identifies a normalized path or an untitled document ID. When that key already has a backup, `protect_existing_draft` assigns a separate key on new, open or save. This prevents a clean tab from deleting a deferred draft when it closes.
- **Unsaved-change protection:** closing a dirty tab shows Save / Discard / Cancel (untitled documents prompt for a path); quitting with dirty documents shows Save all / Discard & quit / Cancel; the window close request is cancelled until resolved.

### 3.9 Settings and persistence (`config.rs`, `settings_ui.rs`)

`Config` stores the theme, typography, window size, presets, last layout, toolbar groups and position, panel visibility, sidebar tab, session restore flag, and last directory. It keeps up to 12 recent files, deduplicated by normalized path. Custom presets map names to `DockState` JSON.

`Config::ui_font` controls menus and panels independently of `TypographySettings::doc_font` (Serif, Sans, or Mono). `TypographySettings` also stores document size, reading width, density, source size, wrapping, line numbers, and visual markers. The app saves settings atomically by renaming a temporary file about 0.8 seconds after the last change and on quit.

Missing fields use `#[serde(default)]`. In otherwise valid settings, `default_if_invalid` resets an unrecognized `ui_font` to Geist or discards an invalid `updates.available` release. Neither case changes the automatic check preference. Malformed JSON still causes `Config::load` to use the full default configuration.

Settings uses `egui::Modal` to keep focus inside the dialog. The category list becomes a selector when space is tight. Only the selected category scrolls. Keyboard shortcuts and About use `responsive_window` in `settings_ui.rs`. `reload_theme` reapplies the global style when the mode, family, custom themes, scale or density changes.

`themes.rs` stores theme families in `Config::theme_family` (`liltmd`, `solarized`, …, or `custom:<name>`). A `ThemeSpec` of nine hex colours is expanded by `palette_from_spec` into all semantic tokens (tints via colour mixing, on-accent text from accent luminance, derived success/warning/danger, scrollbar alphas, shadows). Custom files in `<data dir>/themes/*.json` are read at startup and on demand; a custom theme applies its own `dark` flag when selected.

### 3.10 Automation and benchmarks (`automation.rs`, parts of `app_ui.rs`)

Flags: `--screenshot <path>`, `--theme`, `--theme-family`, `--ui-scale`, `--chrome-density`, `--preset`, `--open`, `--demo`, `--width`, `--height`, `--frames`, `--keep-open`, `--type <text>`, `--keys`, `--click`, `--click-frame`, `--bench`, `--bench-out <path>`, `--version` (`-V`), `--help` (`-h`). Positional arguments are files to open; `LILTMD_TYPE` and `LILTMD_KEYS` provide environment fallbacks for scripted input.

Automation runs construct `Config::default()` (never reading user config), apply theme/family, UI scale, chrome density and preset overrides from flags, apply the demo state on frame 0, and skip recovery prompts. `--type` pushes an `egui::Event::Text` into the input queue at the start of a frame, so text travels through the focused editor exactly like typing. `--screenshot` waits `--frames` frames (default 12), calls `ctx.request_screenshot`, saves the PNG from the callback, and exits (with a hard exit fallback so headless runs can never hang). `--bench` performs 40 single-character edits at the end of the document (one per frame), measures the time from edit to the new revision being parsed (synchronously for small docs, via the worker for large docs), records per-frame UI time after each frame, reads process RSS (Windows `GetProcessMemoryInfo`, Linux `/proc/self/status`), prints `BENCH_REPORT {...}` JSON and optionally writes it to `--bench-out`.

## 4. Native renderers (`liltmd-render`)

### 4.1 Math (`math.rs`)

A recursive-descent parser turns LaTeX into an AST (`Row`, `Text`, `Frac`, `Scripts`, `Sqrt`, `Delim`, `BigOp`, `Space`, `Accent`, `Stack`, `Substack`, `Matrix`). A layout pass measures text with `Painter::layout_no_wrap` and builds a box model (`width`, `ascent`, `descent`, and a paint list of text galleys, lines, polylines and discs); a paint pass draws into the allocated rect with a clip. Supported: Greek letters, relations/arrows/operators, function names, `\text`, `\mathrm`, `\mathbf`, `\mathbb` (maps R/N/Z/Q/C), spacing commands, `^`/`_` (grouped, script size 0.68×, raise 0.40 em, drop 0.22 em), `\frac`/`\dfrac`/`\tfrac` (axis 0.27 em, fractional sizes), `\binom`, `\sqrt` and `\sqrt[n]`, `\left…\right` with stretchy vector delimiters (parentheses, brackets, braces, bars, angle brackets), `\sum`/`\prod`/`\int`/`\bigcup`… with display limits above/below (side scripts for integrals and inline), `\hat \bar \vec \tilde \dot \overline`, `\overset`/`\stackrel`/`\underset`/`\substack`, `matrix`/`pmatrix`/`bmatrix`/`vmatrix`/`Vmatrix`/`Bmatrix`/`cases`/`aligned`/`array` (including column specs, vertical rules and `\hline`/`\hdashline`), unknown commands (rendered upright as their name), and malformed input (unbalanced braces, stray `^`, truncated input) without panics. `show_math_in` lays out math and returns its height; `show_math` centers display math in the available width and returns a hover response. Layouts are cached in a bounded LRU (64 entries; sources up to 16 KiB) keyed by source, display, font size and colour, and cleared when font definitions change. 12 tests cover parsing, layout, caching and `egui::__run_test_ui` smoke rendering.

### 4.2 Mermaid (`mermaid.rs`)

Supports flowcharts (`flowchart`/`graph` with `TD|TB|LR|RL|BT`): node shapes (`[]`, `()`, `([])`, `[[]]`, `[()]`, `(())`, `{}`, `{{}}`, `>]`), quoted labels, all common edge forms with labels, chained links, `&` groups, self-loops, invisible links, subgraph containers around member nodes, ignored styling directives; cycle-safe longest-path layering with barycenter ordering; rounded orthogonal routes for adjacent ranks, an outer channel for skip/back edges, cubic self-loops, arrowheads and wrapped labels. Sequence diagrams (`sequenceDiagram`): participants/actors, eight arrow forms, notes, nested `loop/alt/else/opt/par/and/end` frames, `autonumber`. Unsupported diagram types and parse errors render a labelled card with the raw source clipped to a sensible height. Layout is pure and unit-tested (17 tests including smoke rendering). Uniform fit-to-width scaling and a 2000 px height cap prevent overflow; flow and sequence layouts are cached in 32-entry LRUs (sources up to 32 KiB) and invalidated when fonts change. Limitations: approximate crossing minimisation, and sequence notes do not wrap (node and edge labels do).

## 5. Threading model

| Thread | Work |
| --- | --- |
| UI thread (winit event loop) | Rendering, input, document edits, synchronous parse through 96 KiB, debounced config writes and periodic external stat calls. |
| `liltmd-parse` worker | Parsing and stats above 96 KiB; coalesces queued requests and drops stale revisions. |
| `liltmd-search` worker | Starts on demand for Find above 400,000 bytes. Results must match the active document, revision, query options and request generation. |
| `liltmd-recovery` worker | Scans and prunes drafts in one pass at startup. Automation skips this scan. |
| `liltmd-snapshots` worker | Recovery snapshot materialization, JSON serialization and atomic `<data>/recovery/<key>.json` writes; coalesces queued snapshots per document and skips cancelled/superseded ones. |
| wgpu/eframe | GPU submission on the same thread via wgpu; vsync-driven redraws, event-driven otherwise. |
| rfd | Native dialogs (modal to the calling thread by design of the OS APIs). |

Workers never access app or document state directly: text crosses crossbeam channels as copy-on-write `TextSnapshot`/owned strings, and requests/results carry `doc_id` + revision (recovery writes carry a key and sequence). Shared `Arc<Mutex<...>>` maps and atomics only track latest revision/sequence and shutdown for coalescing and cancellation.

## 6. Testing strategy

See the [testing guide](TESTING.md) for current test commands and coverage. Headless tests exercise the engine, Markdown fixtures, renderers and UI interactions. Desktop captures check layout in both themes. Native dialogs and assistive technology need a separate manual pass.
