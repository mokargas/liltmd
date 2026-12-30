# LiltMD Design System

LiltMD takes its visual cues from a paper notebook. It uses Spectral for long-form text, Geist for controls, and Phosphor (Regular) icons plus a custom app mark. Fine rules separate the warm, neutral panels. Sage green draws attention to active controls and links.

## 1. Principles

1. **Keep the document in view.** Compact toolbars leave room for the text. The document uses `bg_editor` to separate it from the surrounding panels.
2. **Warm neutrals, one accent.** Primary buttons pair pastel green with dark ink. In light mode, thin marks and links use deeper greens so they stand out against the paper.
3. **Typography does the hierarchy.** Spectral (serif) is the default document body; headings are the same face at larger sizes and weight rather than colour or boxes. **Appearance > Interface font** offers Geist (default), Source Sans 3 and Fira Sans. IBM Plex Mono is for code and source.
4. **Contextual over persistent.** Editing controls appear when relevant: the floating toolbar only for a selection, the table toolbar only while a cell is active, block handles on hover, the slash menu on `/`.
5. **Flat and precise.** No gradients, no glassmorphism, no heavy shadows inside the page. Elevation exists only for things that float above the page (menus, toasts, tooltips, the floating toolbar, windows): a soft warm shadow and a 1 px border. Corner radii are small (3–10 px); pills only for chips.
6. **Both themes designed, not inverted.** Light is warm white paper with stone chrome and cocoa ink. Dark pairs espresso and charcoal surfaces with cream text, pale sage accents and warm, low-contrast borders.

## 2. Colour tokens (`liltmd-app/src/theme.rs`)

Every colour in the UI comes from `Palette` (light/dark) or `SyntaxPalette`. Views do not hard-code colours.

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `bg_app` | `#F1EEE8` | `#161513` | Window background, document tab strip |
| `bg_panel` | `#F4F1EC` | `#1C1A18` | Menu bar, toolbar, sidebar, status bar |
| `bg_editor` | `#FCFBF8` | `#201E1B` | Document surface |
| `bg_elevated` | `#FFFFFF` | `#2A2724` | Menus, popups, toasts, windows, inactive search chips |
| `bg_subtle` | `#F4F1EA` | `#272421` | Front matter card, stepper values, table header fallback |
| `bg_hover` | `#E7E1D5` | `#2E2A26` | Hover fills |
| `bg_active` | `#D9D2C3` | `#39342E` | Pressed fills |
| `bg_selected` | `#DAF2E3` | `#203328` | Active outline row, selected table cell, active slash item |
| `text_primary` | `#26231F` | `#ECE6DB` | Body text, active labels |
| `text_secondary` | `#564F46` | `#A79F93` | Icons, secondary labels, quotes (7.2:1 on panel in light) |
| `text_tertiary` | `#6F685C` | `#999185` | Section labels, metadata, markers, hints |
| `text_disabled` | `#A8A194` | `#565049` | Disabled controls |
| `text_on_accent` | `#08150E` | `#08150E` | Text/icons on accent fills |
| `text_on_danger` | `#FFFFFF` | `#1B120D` | Labels and icons on solid destructive buttons |
| `border_subtle` | `#E0DACE` | `#2E2A25` | Hairlines, dividers, panel separators |
| `border_strong` | `#948A76` | `#635A4E` | Inactive chip borders, checkboxes, toolbar separators |
| `input_border` | `#948A76` | `#8A8072` | Input outlines. Dark themes target at least 3:1 against both `bg_editor` and `bg_elevated`. |
| `accent` | `#559271` | `#98D4B2` | Active underline, checkboxes, bullets and search matches |
| `accent_fill` | `#A2DCBB` | `#98D4B2` | Primary buttons and theme swatches |
| `accent_hover` | `#8ECBA8` | `#B1E2C5` | Hover on accent fills |
| `accent_pressed` | `#7CBD99` | `#BEEAD0` | Pressed accent fills |
| `accent_soft` | `#D0EEDC` | `#243B2E` | Selected toolbar buttons, chips, segments, and theme rows |
| `accent_text` | `#21563C` | `#B1E2C5` | Accent labels, icons, selection outlines, and focus rings |
| `link` | `#276345` | `#A2DCBB` | Hyperlinks |
| `selection` | `#629B7B` | `#45735A` | Text selection background, at least 3:1 against `bg_editor` |
| `selection_text` | `#08150E` | `#F5F0E8` | Selected text |
| `caret` | `#346E50` | `#98D4B2` | Caret stroke |
| `code_bg` / `code_border` | `#F3F0E9` / `#E4DED2` | `#1A1816` / `#35302B` | Code cards, inline code runs |
| `quote_bar` | `#98D4B2` | `#45735A` | Blockquote left rule |
| `table_header` / `table_border` | `#F5F2EC` / `#E2DCD1` | `#272421` / `#38332D` | Editable table header fill, grid lines and borders |
| `success` / `warning` / `warning_soft` | `#4C7650` / `#9A6B1C` / `#FAF0DB` | `#87B08B` / `#D8A85C` / `#362C1C` | Saved dot, external-change and parse-pending banners |
| `danger` / `danger_soft` | `#A93A2A` / `#FAE8E3` | `#E27C66` / `#3B231E` | Errors, destructive buttons, conflict banner |
| `shadow` | `#2A241C` @ 15% premultiplied | `#000000` @ 40% | Popup/menu/toast/window shadows |
| `scrollbar` / `scrollbar_hover` | ink @ 20% / 40% | cream @ 15% / 33% | Scrollbar handle (via `widgets.inactive/hovered.bg_fill`) |
| `math_bg` / `mermaid_bg` | `#F7F4EE` | `#262320` | Math and diagram cards |
| `mark_bg` | `#F8E3A8` | `#5A491F` | Reserved for search-mark highlights |
| `overlay` | ink @ 22% | black @ 50% | Modal backdrop / overlays |

**Syntax palette.** Light: plain `#2E2A26`, comment `#8C8579`, string `#5C7746`, keyword `#276345`, number/constant `#94641C`, function `#3B6876`, type `#745789`, variable `#4A453E`, operator `#6B645A`, punctuation `#8A8377`, tag `#276345`, attribute `#94641C`, heading `#2A2723`. Dark: plain `#E6DFD3`, comment `#80796D`, string `#A8BD8A`, keyword `#98D4B2`, number/constant `#DAB46C`, function `#8EBCC5`, type `#C5A8D6`, variable `#CFC7BA`, operator `#A79F93`, punctuation `#8A8277`, tag `#98D4B2`, attribute `#DAB46C`, heading `#ECE6DB`. LiltMD's own syntax colours are hand-tuned; other theme sets derive them with `SyntaxPalette::from_palette`. The same palette colours both fenced code cards (via `TokenKind`) and Markdown source highlighting.

## 3. Typography

| Role | Face | Size / weight | Notes |
| --- | --- | --- | --- |
| LiltMD wordmark | Spectral SemiBold | 36 px on Welcome | `widgets::wordmark`; About uses the 18 px `dialog_title` heading beside the mark |
| Section labels | Interface SemiBold | 10.5 px, uppercase, +tracking via caps, `text_tertiary` | “OUTLINE”, “FRONT MATTER · YAML”, menu group titles |
| Toolbar labels | Interface Medium | 12.5 px | Layout menu, heading block label |
| Menu items | Interface Regular | 13 px; shortcuts 11 px `text_tertiary` right-aligned | `theme.control_height()` rows (32 px at 100%) |
| Body UI | Interface Regular | 13.5 px | Buttons 13 px Medium; small 11.5 px for meta. All interface text scales with Interface scale via `fonts::fs` |
| Kbd hints | Interface Medium | 10.5 px on `bg_subtle` chip | `Ctrl+N`, `F1`, `Esc` |
| Document body | Spectral, Fira Sans, IBM Plex Mono, or Geist (`DocFont`) | default 16 px (13–26 configurable) | Line height 1.52× default; 1.42× compact, 1.62× airy. Headings follow the body typeface. Inline code uses IBM Plex Mono. |
| Headings | same family, bold | H1 1.95×, H2 1.55×, H3 1.28×, H4 1.12×, H5 1.0×, H6 0.92× of body | Line height 1.18–1.24 |
| Blockquote | body face, regular | body size, `text_secondary`, 3 px `quote_bar` rule at +3 px | Indented 18 px |
| Inline code / code cards | IBM Plex Mono | Inline 0.88× body; code cards 0.86× body (11.5–16 px), line height 1.58× | Code card header label Interface SemiBold 10.5 px uppercase |
| Math | Spectral/fallback proportional | 1.06× body for display, 1.12× in cards | Painted by `liltmd-render` |
| Source editor | IBM Plex Mono (Regular/Medium/Bold/Italic) | default 14.5 px (11–22 configurable), line height 1.62× | Markdown markers dimmed `text_tertiary`; markers are hidden in Preview and by default in Visual (the Show Markdown markers setting dims them; the active inline editor shows them while editing) |
| Status bar | Interface Regular / Plex Mono | 11 px | Mono for EOL/encoding and benchmark readout |

**Settings > Typography > Body typeface** controls Visual and Preview independently of the interface font. **Serif** uses Spectral by default. The other choices are **Sans** (Fira Sans), **Mono** (IBM Plex Mono), and **Geist**.

Typography also controls document size (13–26 px), reading width (480–1200 px, default 760), and density (Compact, Cosy, or Airy). Density changes line height, paragraph gaps, heading margins, and block spacing via `density_scale()` and `doc_line_gap`. The interface itself has its own **Interface scale** (80–130%) and **Interface density** (Compact/Regular/Roomy) controls under Appearance. The document column is centered with a minimum 20–24 px margin (and ~44–54 px for the gutter) and capped at the reading width, never wider than the pane.

## 4. Layout and metrics

`Metrics`: radii stay fixed at `radius_sm = 4`, `radius_md = 6`, `radius_lg = 10`; base px values at 100% Regular are toolbar 44, tab bar 42, status bar 28, control height 32, icon 18 and panel padding 14. The px metrics scale with **Interface scale** (80–130%, `Metrics::scaled`), and chrome boxes, padding, control heights and panel heights also multiply by **Interface density** (Compact 0.88×, Regular 1.0×, Roomy 1.14×, `Theme::chrome_scale`). Use `theme.unit()` (interface scale × chrome scale) for boxes, paddings and derived sizes: `base_px * theme.unit()`. Use `theme.control_height()` (32 × unit) for buttons, menu items, segmented controls, and the contents of document tabs. Use `theme.toolbar_height()`, `theme.tab_height()` and `theme.status_height()` (44/42/28 × unit) for panel heights. Text and icon glyph sizes never include chrome density: use `fonts::fs(base)` (base × interface scale) for every interface font and `widgets::phosphor(size)` for icons; document typography keeps its own size settings. Global spacing in `apply_global`: item spacing 8×6, button padding 10×5, scrollbar width 9 px (unscaled, not floating), menu margin 6, window margin 12, indent 18, interact size 32×28; those spacing values scale by interface scale × document `density_scale()`. Margins are `i8` in egui 0.38.

**Window regions**

- **Tab strip (42 px).** Document tabs scroll horizontally above the menus and sit flush against a single 1 px divider. A 2 px accent underline spans the full width of the active tab. A dot marks unsaved changes. Click the X or middle-click to close a tab. Right-click for more close options without switching tabs. The **+** button creates a document and stays outside the scrolling area.
- **Menu bar (36 px).** File, Edit, View, Format, Insert and Help sit on the left. Groups that do not fit move under **More**. Focus, Find, theme and Settings stay on the right.
- **Toolbar (44 px).** Settings can hide individual groups (File, Edit, Format, Blocks, Insert, Workspace), hide the toolbar, or move it to the bottom. **Layout** opens the preset menu, which marks the current preset. When Preview takes focus, **Preview active** and **Select text to copy** replace the editing controls without moving the document.
- **Sidebar (left, resizable 190–440 px, default 240, all × `theme.unit()` and capped by the viewport width):** a segmented control “Outline | Find” with a compact hide button; Outline shows the heading tree; Find shows the find/replace controls (search field, match counter with previous/next, `Aa`/`Word`/`.*` chips, replace field, Replace / Replace all, inline regex errors).
- **Dock area.** Pane tabs use the same strip height, top padding, and full-width active underline as file tabs. Each tab fits its label and close button. Panes use `bg_editor`. A 1 px `border_subtle` divider sits directly below the underline. The 1 px separators between panes change from `border_subtle` to `accent` on hover or drag.
- **Status bar (28 px).** The left side shows the save state and file name or path. **Parsing…** appears if a background parse takes longer than 250 ms. The right side shows the current heading, document statistics, line endings, encoding, and, in benchmark mode, frame time.
- **[Welcome](screenshots/light-welcome.png).** With no document open, the 52 px brand mark sits beside the 36 px LiltMD wordmark and an italic Spectral tagline. The **New document** and **Open file…** buttons wrap when space is tight. Recent files and keyboard hints follow. [About](screenshots/dark-about.png) shows the same mark at 44 px beside the 18 px dialog heading.

**Document views** share the same column geometry: centered column capped at reading width, 26 px top padding, comfortable bottom padding (60–110 px). Visual and Preview show block content with consistent rhythm from `block_gap` (10 px × density plus extra space around headings and before/after feature blocks).

## 5. Components (`liltmd-app/src/widgets.rs`)

Selection and focus are independent. Selected chips, segments, and theme rows keep their `accent_soft` fill and 1 px `accent_text` outline when focus moves. `focus_ring` draws a separate 1.5 px `accent_text` stroke outside the focused control with a 1 px gap. Base sizes below are logical pixels at 100% Regular; most custom widget boxes scale with `theme.unit()` (a few contextual overlays use fixed point sizes), control rows use `theme.control_height()`, and label sizes use `fonts::fs` unless noted.

| Component | Anatomy and states |
| --- | --- |
| Icon button (`icon_button`, `icon_button_sized`) | 32 px square with a 19 px Phosphor icon by default. Hover and press use `bg_hover` and `bg_active`. Selected buttons use `accent_soft`, then `accent_hover` or `accent_pressed` with `text_on_accent`. Disabled icons use `text_disabled`. |
| Toolbar button | Control height (32 px at 100%), icon-only (34 px wide) or icon + 12.5 px Medium label with 11/18/6/11 px padding; same state colours as icon buttons. |
| Button (`button`) | `theme.control_height()` sets the height. Primary uses `text_on_accent`. Secondary has a `border_strong` outline. Ghost rests on a transparent background. Danger uses `danger` on `danger_soft`, then `text_on_danger` on solid `danger` on hover or press. |
| Chip (`chip`) | Search options use 26 px pills with checkbox semantics. Inactive chips use `bg_elevated` and `border_strong`. Hover changes the fill to `bg_hover`. |
| Segmented control (`segmented`) | The `bg_app` track has a 1 px `border_subtle` outline and a 2 px inset. Each option reserves room for its selected label so the control stays the same width when selection changes. |
| Switch (`switch`) | 40×22 px track, `border_strong` off and `accent` on. Knob uses `bg_elevated` off in light, `text_primary` off in dark and `text_on_accent` on (`text_disabled` when disabled); 120 ms animation, focus ring and pointer cursor. Expose the row label and checked state as a checkbox. |
| Stepper (`stepper`) | Laid out for right-to-left setting rows: **+** button (28 px) on the right, 66×28 px mono value field on `bg_subtle` with a 1 px `border_subtle` outline, **−** button on the left (so it reads `− 17px +`); clamps and steps by configured increments. |
| Input field (`input_field`) | Search and preset fields use `bg_editor`, `input_border`, and a `text_tertiary` placeholder. Focus on the inner `TextEdit` adds a ring around the field. |
| Menu item (`menu_item`) | 32 px row, 10 px padding, optional 16 px accent icon (tinted, disabled when disabled), 13 px `text_primary` label, right-aligned 11 px shortcut hint, hover `bg_hover`, pointer cursor. Checkmarks are shown as “✓” in the label. |
| Theme set row (`theme_set_row`) | [Settings](screenshots/light-settings.png) shows light and dark swatches beside each name. A check mark identifies the selected theme. The row reports the full name to egui even if the visible label ends in an ellipsis. |
| Section label / separators | Uppercase 10.5 px SemiBold `text_tertiary`; 1 px `border_subtle` hairlines (menu separators have 4 px spacing). |
| Kbd (`kbd`) | 10.5 px Medium `text_secondary` on `bg_subtle` with 1 px `border_strong`, 4 px radius, 6×3 padding. |
| Menu / popup frame | `bg_elevated`, 1 px `border_subtle`, 6 px radius, 5 px inner margin, shadow offset [0,6] blur 18. |

**Contextual document controls**

- **Floating selection toolbar** (Visual): elevated card with shadow and 4×3 px margin containing 28 px icon buttons: Bold, Italic, Strikethrough, Inline code, Link. Positioned centred above the selection, clamped to the viewport, flipping below when there is not enough room above.
- **Slash menu**: 300 px wide elevated card anchored 6 px below the caret; search header with magnifier icon and “Type to filter blocks…” or the current query; hairline; scrollable list (max 300 px) of 36 px rows with 16 px icon in accent when selected, 13 px Medium label and 11 px tertiary hint; selected/hover rows use `bg_selected`/`bg_hover`.
- **Block menu**: 228 px elevated card with “TURN INTO” section, Paragraph/H1–H3/Bullet/Ordered/Task/Quote, separator, Duplicate, Move up/down (disabled at bounds), separator, Delete (trash icon).
- **Table toolbar**: full table-width 30 px `bg_subtle` bar with 1 px border and 6 px radius; 26 px icon buttons: insert row above/below (row glyph with arrow), delete row (`ROWS` glyph in the danger tone, soft-red hover), separator, insert column left/right, delete column (`COLUMNS` glyph in the danger tone), separator, left/center/right alignment (active alignment shown as an accent toggle). Destructive actions are visually distinct from the insert actions that appeared as look-alike `−` glyphs before; disabled states where not applicable (delete the header row, delete the only column).
- **Block gutter**: the `⋮⋮` handle appears on hover or keyboard focus. Click for block actions. With the handle focused, Alt+Up or Alt+Down moves the block and keeps focus on its handle. During a drag, a 2 px line with a 3 px dot marks the drop gap. Esc or release outside the pane cancels the move.
- **Source caret**: a short accent mark and a light tint identify the wrapped row that contains the caret, even with line numbers off. Both disappear when the editor loses focus or you select text. Selected text uses `selection_text` on `selection` at a contrast of at least 4.5:1 in built-in themes.
- **Toasts**: bottom-right stack (max 4), elevated cards with a status icon (info `text_secondary`, success check-circle `success`, error warning `danger`), 12.5 px message, 20 px dismiss X, auto-dismiss ~3.8 s, shadow.

**Banners** above the document: `warning_soft` for external change / missing file with a cloud-download or warning icon, `danger_soft` for conflicts, `accent_soft` for informational notices with an info icon; 12.5 px SemiBold title, 11.5 px secondary explanatory line, right-aligned Secondary buttons.

**Modals** use the `overlay` backdrop and share an elevated frame with Settings, Keyboard shortcuts and About. Cards use 400–480 px of content width, 22 px padding, an 18 px semibold heading and 13.5 px secondary text, scaled to the interface. A divider separates actions from the content. Keep the primary action on the left and destructive alternatives distinct. Focus the name field on entry or the safe action on a confirmation. Escape cancels the current step.

**Preset forms.** Keep the edited name across repaints. Request focus only when the form opens so Tab can move to the actions. Reject blank names, built-in names and unchanged renames. Enter submits a valid name. If the name already exists, Escape returns from the replacement confirmation to the populated form.

**Recovery and saves.** Recovery rows show selectable paths and scroll independently of the footer. Confirm the draft count before discarding backups. **Decide later** leaves snapshots on disk. Save errors show the document, destination and reason. Cancelling the native **Save as…** picker returns to the error dialog.

**Icons.** Controls use `egui-phosphor` Regular. `widgets::brand_mark` and the window icon both use `assets/icons/liltmd-256.png`. See [App icons](PACKAGING.md#app-icons) for the platform files and verification command.

## 6. Motion and focus

**Focus mode** shows only the active document pane. On entry or a pane change, a two-second cue shows the pane title and **Esc to exit Focus**. It takes no input and does not shift the text. Visual hides block handles and the floating selection toolbar. **Preview · Read-only** allows selection and copying but never edits the document. Task circles in Preview show status without acting as checkboxes.

Animations are subtle and functional: the switch knob eases (120 ms), button/row hover colours switch immediately (no fades that lag the pointer), scroll-to-target is a single programmatic jump (no inertial animation). Settings → Accessibility → **Reduce motion** sets the global egui `animation_time` to zero so switches and any animated state snap directly to their final state (static first frame, no motion); the setting is persisted. The UI requests repaints only when work is pending (background parse, automation, toasts). Keyboard focus is visible on every custom control as an accent ring (`focus_ring` / per-widget logic). The primary text editor draws a 1.5 px accent caret.

## 7. Accessibility

- Tests require at least 4.5:1 contrast for primary button labels at rest, on hover, and when pressed in both modes of every built-in theme. They also check selected labels, destructive buttons, and secondary and tertiary text on specific backgrounds. These checks do not cover arbitrary custom colours.
- Segments and theme rows report radio button roles, names, and selection state through `WidgetInfo`. Search chips report independent checkbox states. Use the [manual checklist](TESTING.md#7-manual-qa-checklist) to check keyboard navigation.
- State is never conveyed by colour alone: saved/unsaved has a dot plus text; active items have fills plus borders/underlines; disabled controls reduce contrast and reject interaction; errors have icon plus text.
- Text is never clipped by fixed boxes except where ellipsis is explicit; blocks wrap to the reading column; long paths are truncated with an ellipsis mid-hierarchy (path tooltip on tabs).
- High-DPI: all sizes are logical points; egui's native pixels-per-point scaling and font atlas render crisp text and vector icons at any DPI.

## 8. Theme sets and custom themes

For a new built-in set, register a `ThemeFamily` in `BUILTIN_FAMILIES` and return light and dark `ThemeSpec` values from `builtin_spec` in `themes.rs`. For a new colour token, update `Palette::light()` and `Palette::dark()` in `theme.rs` and `palette_from_spec` in `themes.rs` so custom themes also supply the token.

**Shipped theme sets** (`themes.rs`, selectable under Settings → Appearance → Theme set, each with a light and a dark variant): LiltMD (the default warm-paper pair), Solarized, Gruvbox, Nord, Catppuccin, Tokyo Night and GitHub. LiltMD uses the hand-tuned `Palette` and `SyntaxPalette` in `theme.rs`; every other set is defined by a compact `ThemeSpec` (nine colours) from which the full semantic `Palette` (`palette_from_spec`) and `SyntaxPalette::from_palette` are derived: hover/active/selection tints, accent soft/hover/pressed, borders, quote bar, table header, shadows, scrollbar and on-accent text (chosen from measured accent luminance). A preview swatch pair (light page + accent, dark page + accent) shows each set in the picker.

**Custom themes:** any `*.json` file in `<data dir>/themes/` (the folder is created automatically; `LILTMD_DATA_DIR` relocates it) is loaded at startup and appears in the Theme set list. A file holds one `ThemeSpec` or an array of them:

```json
{
  "name": "Ocean Breeze",
  "dark": false,
  "bg_app": "#EAF3F7", "bg_panel": "#E3EEF4", "bg_editor": "#F7FBFD", "bg_elevated": "#FFFFFF",
  "text": "#173042", "muted": "#3E5C6E", "accent": "#0E7C86", "border": "#C5D9E3", "code_bg": "#EDF5F9"
}
```

Invalid files are skipped and listed under the theme list. Settings offers **Reload theme files**, **Save current as theme file** (writes the active palette to a new spec you can edit) and **Open themes folder** (opens it in the OS file manager). A custom theme sets its own light/dark mode when selected. `--theme-family <id>` selects a set or `custom:<name>` for automation and screenshots.

## 9. Design system code map

| Concern | Location |
| --- | --- |
| Palette, syntax palette, metrics, typography settings, global style application | `theme.rs` |
| Theme sets, custom theme files, spec → palette derivation, swatches | `themes.rs` |
| Font registration, named families and interface scale (`fonts::fs`) | `fonts.rs` |
| Custom controls and frames | `widgets.rs` |
| Dock styling and preset layouts | `workspace.rs` |
| Rich document rendering (type scale, colours, blocks) | `rich.rs` |
| App chrome (tabs, toolbar, sidebar, status, banners, modals, toasts) | `app_ui.rs`, `app_ui/`, `app.rs` |
| Settings, shortcuts, about windows | `settings_ui.rs` |
| Document views | `views/*.rs`, `views/visual/` |

When adding UI: pick tokens from `Palette`, sizes from `Metrics`/`TypographySettings`, icons from `egui_phosphor::regular`, primitives from `widgets.rs`; verify in both light and dark screenshots.
