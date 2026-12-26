# Seemd Design System

Seemd looks like a well-made paper notebook that happens to run natively on the GPU: warm paper surfaces, ink typography, fine rules and a single restrained persimmon accent used only where attention belongs. The goal is a content-first aesthetic in the spirit of Notion's calm, but with its own identity — Spectral serif long-form text, warm neutral stone tones, compact Fira Sans chrome and a custom painted icon set — and none of Notion's interface, colours, illustrations or identity.

## 1. Principles

1. **The document is the hero.** Chrome is quiet and compact: a 42 px tab strip, a 36 px toolbar without borders except one hairline, a 26 px status bar. Document surfaces (`bg_editor`) are the lightest or deepest tone in the window so text sits on the calmest area.
2. **Warm neutrals, one accent.** Surfaces are stone/warm-grey with a slight yellow-brown undertone; text is warm ink. The persimmon accent (`#B5542F` light, `#E08A5F` dark) marks active controls, links, caret, list bullets, focus and selection toolbars — never decoration.
3. **Typography does the hierarchy.** Spectral (serif) is the default document body; headings are the same face at larger sizes and weight rather than colour or boxes. Fira Sans is the interface voice; IBM Plex Mono is code and source.
4. **Contextual over persistent.** Editing controls appear when relevant: the floating toolbar only for a selection, the table toolbar only while a cell is active, block handles on hover, the slash menu on `/`.
5. **Flat and precise.** No gradients, no glassmorphism, no heavy shadows inside the page. Elevation exists only for things that float above the page (menus, toasts, tooltips, the floating toolbar, windows): a soft warm shadow and a 1 px border. Corner radii are small (3–10 px); pills only for chips.
6. **Both themes designed, not inverted.** Light is warm white paper with stone chrome and cocoa ink. Dark is espresso/charcoal with cream text, slightly warmed accent and deeper, quieter surfaces; borders are warm and low-contrast rather than grey-on-black lines.

## 2. Colour tokens (`seemd-app/src/theme.rs`)

Every colour in the UI comes from `Palette` (light/dark) or `SyntaxPalette`. Views do not hard-code colours.

| Token | Light | Dark | Use |
| --- | --- | --- | --- |
| `bg_app` | `#F1EEE8` | `#161513` | Window background behind panels |
| `bg_panel` | `#F4F1EC` | `#1C1A18` | Tab strip, toolbar, sidebar, status bar |
| `bg_editor` | `#FCFBF8` | `#201E1B` | Document surface |
| `bg_elevated` | `#FFFFFF` | `#2A2724` | Menus, popups, toasts, windows, pressed segments |
| `bg_subtle` | `#F4F1EA` | `#272421` | Front matter card, search options, chips, segmented track, table header fallback |
| `bg_hover` | `#E7E1D5` | `#2E2A26` | Hover fills |
| `bg_active` | `#D9D2C3` | `#39342E` | Pressed fills |
| `bg_selected` | `#F1E5DA` | `#3B2E26` | Active outline row, selected table cell, active slash item |
| `text_primary` | `#26231F` | `#ECE6DB` | Body text, active labels |
| `text_secondary` | `#564F46` | `#A79F93` | Icons, secondary labels, quotes (7.2:1 on panel in light) |
| `text_tertiary` | `#6F685C` | `#8D8579` | Section labels, metadata, markers, hints (≥4.8:1 on light surfaces, 4.1:1 on dark elevated) |
| `text_disabled` | `#A8A194` | `#565049` | Disabled controls |
| `text_on_accent` | `#FFFFFF` | `#1B120D` | Text/icons on accent fills |
| `border_subtle` | `#E0DACE` | `#2E2A25` | Hairlines, dividers, panel separators |
| `border_strong` | `#948A76` | `#635A4E` | Control outlines, pill/segment borders, input borders, checkboxes, table borders, toolbar separators (3.0:1 light / 2.6:1 dark against panels) |
| `accent` | `#AB4C28` | `#E08A5F` | Primary buttons, focus, active underline, checkboxes, bullets, caret (5.5:1 with white text in light) |
| `accent_hover` | `#964020` | `#EE9E77` | Hover on accent fills |
| `accent_pressed` | `#813418` | `#F4B190` | Pressed accent fills |
| `accent_soft` | `#F5E4DA` | `#3B2B22` | Active toolbar buttons, chips, primary-soft fills |
| `accent_text` | `#8E3E1F` | `#E99C75` | Accent-coloured text and icons on neutral surfaces |
| `link` | `#94421E` | `#EA9F79` | Hyperlinks |
| `selection` | `#EFDBC9` | `#4B3B30` | Text selection background in editors |
| `selection_text` | `#2A2723` | `#F5F0E8` | Selected text |
| `caret` | `#B5542F` | `#E08A5F` | Caret stroke |
| `code_bg` / `code_border` | `#F0EDE6` / `#E4DED2` | `#1A1816` / `#35302B` | Code cards, math cards, inline code runs |
| `quote_bar` | `#D9BAA6` | `#7E5B46` | Blockquote left rule |
| `table_header` / `table_border` | `#F5F2EC` / `#E2DCD1` | `#272421` / `#38332D` | Editable table header fill, grid lines and borders |
| `success` / `warning` / `warning_soft` | `#4C7650` / `#9A6B1C` / `#FAF0DB` | `#87B08B` / `#D8A85C` / `#362C1C` | Saved dot, external-change and parse-pending banners |
| `danger` / `danger_soft` | `#A93A2A` / `#FAE8E3` | `#E27C66` / `#3B231E` | Errors, destructive buttons, conflict banner |
| `shadow` | `#2A241C` @ 15% premultiplied | `#000000` @ 40% | Popup/menu/toast/window shadows |
| `scrollbar` / `scrollbar_hover` | ink @ 20% / 40% | cream @ 15% / 33% | Scrollbar handle (via `widgets.inactive/hovered.bg_fill`) |
| `math_bg` / `mermaid_bg` | `#F7F4EE` | `#262320` | Math and diagram cards |
| `mark_bg` | `#F8E3A8` | `#5A491F` | Reserved for search-mark highlights |
| `overlay` | ink @ 22% | black @ 50% | Modal backdrop / overlays |

**Syntax palette.** Light: plain `#2E2A26`, comment `#8C8579`, string `#5C7746`, keyword `#A54A2A`, number/constant `#94641C`, function `#3B6876`, type `#745789`, variable `#4A453E`, operator `#6B645A`, punctuation `#8A8377`, tag `#A54A2A`, attribute `#94641C`, heading `#2A2723`. Dark: plain `#E6DFD3`, comment `#80796D`, string `#A8BD8A`, keyword `#E6926E`, number/constant `#DAB46C`, function `#8EBCC5`, type `#C5A8D6`, variable `#CFC7BA`, operator `#A79F93`, punctuation `#8A8277`, tag `#E6926E`, attribute `#DAB46C`, heading `#ECE6DB`. The same palette colours both fenced code cards (via `TokenKind`) and Markdown source highlighting.

## 3. Typography

| Role | Face | Size / weight | Notes |
| --- | --- | --- | --- |
| App title / window headings | Spectral SemiBold | 30 px (welcome), 16–22 px (dialogs) | Only used in welcome/about/wordmark |
| Section labels | Fira Sans SemiBold | 10.5 px, uppercase, +tracking via caps, `text_tertiary` | “OUTLINE”, “FRONT MATTER · YAML”, menu group titles |
| Toolbar labels | Fira Sans Medium | 12.5 px | Workspace preset name, heading block label |
| Menu items | Fira Sans | 13 px; shortcuts 11 px `text_tertiary` right-aligned | 30 px rows |
| Body UI | Fira Sans | 13.5 px | Buttons 13 px Medium; small 11.5 px for meta. All interface text scales with Interface scale via `fonts::fs` |
| Kbd hints | Fira Sans Medium | 10.5 px on `bg_subtle` chip | `Ctrl+N`, `F1`, `Esc` |
| Document body | Spectral, Fira Sans or IBM Plex Mono (`DocFont`) | default 17 px (13–26 configurable) | Line height 1.52× default; 1.42× compact, 1.62× airy. Headings and inline code use the same family / mono |
| Headings | same family, bold | H1 1.95×, H2 1.55×, H3 1.28×, H4 1.12×, H5 1.0×, H6 0.92× of body | Line height 1.18–1.24 |
| Blockquote | body face, regular | body size, `text_secondary`, 3 px `quote_bar` rule at +3 px | Indented 18 px |
| Inline code / code cards | IBM Plex Mono | Inline 0.88× body; code cards 0.86× body (11.5–16 px), line height 1.58× | Code card header label Fira Sans SemiBold 10.5 px uppercase |
| Math | Spectral/fallback proportional | 1.06× body for display, 1.12× in cards | Painted by `seemd-render` |
| Source editor | IBM Plex Mono (Regular/Medium/Bold/Italic) | default 14.5 px (11–22 configurable), line height 1.62× | Markdown markers dimmed `text_tertiary`; inline markers visible by default in Visual, hidden in Preview |
| Status bar | Fira Sans / Plex Mono | 11 px | Mono for EOL/encoding and benchmark readout |

Document typography is configurable in Settings: body typeface (**Serif** Spectral / **Sans** Fira Sans / **Mono** IBM Plex Mono, `DocFont`), document size (13–26 px), reading width (480–1200 px, default 760), density (Compact/Cosy/Airy: line height, paragraph gap, heading margins and block spacing all scale via `density_scale()` and `doc_line_gap`). The interface itself has its own **Interface scale** (80–130%) and **Interface density** (Compact/Regular/Roomy) controls under Appearance. The document column is centered with a minimum 20–24 px margin (and ~44–54 px for the gutter) and capped at the reading width, never wider than the pane.

## 4. Layout and metrics

`Metrics`: `radius_sm = 4`, `radius_md = 6`, `radius_lg = 10`; base toolbar 44 px tall; tab bar 42 px; status bar 28 px; control height 32 px; icon size 18 px; panel padding 14 px. All of these scale with the **Interface scale** setting (80–130%, `Metrics::scaled`) and the toolbar heights/control heights/padding also scale with **Interface density** (Compact 0.88×, Regular 1.0×, Roomy 1.14×, `Theme::chrome_scale`). Text sizes use `fonts::fs(base)` = base × interface scale. Global spacing: item spacing 8×6, button padding 9×4.5, scrollbar width 9 px (not floating), menu margin 6, window margin 10, indent 18, interact size 32×26. Margins are `i8` in egui 0.38.

**Window regions**

- **Tab strip (top, 42 px):** hamburger menu button, horizontally scrollable document tabs (height 32 px, rounded top corners 7 px, active tab filled `bg_editor` with a 2 px accent underline inset 8 px, unsaved dot in accent before the title, close X on the active/hovered tab or on hover of the X itself; middle-click closes), a `+` button for a new document, and right-aligned global controls: distraction-free, find, theme toggle (sun/moon), settings.
- **Toolbar (36 px, top by default, optionally bottom):** groups separated by 22 px hairlines — File (new/open/save), Edit (undo/redo with labels in tooltips), Format (bold/italic/strikethrough/code/link), Blocks (heading selector popup showing the current block type, bullet, numbered, task, quote, code block), Insert (table, image, math, Mermaid), Workspace (right-aligned: preset menu button showing the active preset, sync toggle, sidebar toggle). Each group can be hidden in Settings; the whole toolbar can be hidden or moved to the bottom.
- **Sidebar (left, resizable 190–440 px, default 240):** a segmented control “Outline | Find” with a compact hide button; Outline shows the heading tree; Find shows the find/replace controls (search field, match counter with previous/next, `Aa`/`Word`/`.*` chips, replace field, Replace / Replace all, inline regex errors).
- **Dock area:** pane tabs are compact (not stretched), 32 px, active pane tab has an accent underline, each tab has an X; panes carry the dock background `bg_editor`; separators are 1 px `border_subtle` turning accent on hover/drag.
- **Status bar (26 px):** left — coloured saved/unsaved dot, state text, path (or “Unsaved document”), “Parsing…” in warning colour while a background parse is pending; right — current heading, word/line/reading-time counts, EOL and UTF-8 (BOM) indicator, and frame time in benchmark mode.
- **Welcome screen (no documents):** centred 520 px column with a 46 px accent rounded-square “S” mark, “Seemd” wordmark, Spectral italic tagline, primary “New document” and secondary “Open file…” buttons, a hairline, “RECENT FILES” list (40 px rows with icon, name, parent path, hover fill and a fade-in remove X) or a quiet empty hint, and a row of kbd hints.

**Document views** share the same column geometry: centered column capped at reading width, 26 px top padding, comfortable bottom padding (60–110 px). Visual and Preview show block content with consistent rhythm from `block_gap` (10 px × density plus extra space around headings and before/after feature blocks).

## 5. Components (`seemd-app/src/widgets.rs`)

| Component | Anatomy and states |
| --- | --- |
| Icon button (`icon_button`, `icon_button_sized`) | 32 px square (sized variants scale from their base, e.g. 26–28 px for contextual toolbars), Phosphor regular icon 19 px (17–18 px in dense contexts), transparent resting, `bg_hover` on hover, `bg_active` while pressed, accent-soft + accent-text when `active`, accent fill + on-accent text when active and hovered, 1 px accent focus rectangle, disabled `text_disabled`. |
| Toolbar button | Control height (32 px at 100%), icon-only (34 px wide) or icon + 12.5 px Medium label with 11/18/6/11 px padding; same state colours as icon buttons. |
| Button (`button`) | Primary: accent fill, on-accent Medium 13 px label, 16 px horizontal padding, control height (32 px); Secondary: `bg_elevated` + `border_strong` outline; Ghost: transparent → `bg_hover` with `text_primary` on hover/focus; Danger: `danger_soft` + danger text → solid `danger` on hover/press. 5 px radius, 1.5 px accent ring outside on keyboard focus, pointer cursor when enabled. |
| Chip (`chip`) | 26 px pill: `bg_elevated` + 1 px `border_strong` resting, `bg_hover` on hover, `accent_soft` + 1 px accent border + accent text when active (used for search options). |
| Segmented control (`segmented`) | Control-height track on `bg_app` with 1 px `border_strong` border, 2 px inset; selected segment is an elevated card with `border_strong` outline; labels 12 px Medium/SemiBold. Used for theme mode, interface density, sidebar tabs, body typeface. |
| Switch (`switch`) | 40×22 px pill track, animated (120 ms) knob interpolation left↔right; track `border_strong` off, `accent` on, knob warm white; focus ring; pointer cursor. |
| Stepper (`stepper`) | Laid out for right-to-left setting rows: **+** button (28 px) on the right, 66×28 px mono value field on `bg_subtle` with a 1 px `border_subtle` outline, **−** button on the left (so it reads `− 17px +`); clamps and steps by configured increments. |
| Input field (`input_field`) | `bg_editor` fill, 1 px `border_strong` border, 5 px radius, 10×6 px padding, 12.5 px text, placeholder `text_tertiary`; focus ring comes from the inner `TextEdit` caret. |
| Menu item (`menu_item`) | 32 px row, 10 px padding, optional 16 px accent icon (tinted, disabled when disabled), 13 px `text_primary` label, right-aligned 11 px shortcut hint, hover `bg_hover`, pointer cursor. Checkmarks are shown as “✓” in the label. |
| Theme set row (`theme_set_row`) | 34 px selectable row in Settings: 17 px light + dark preview swatches (page fill with accent dot), theme name 12.5 px Medium/SemiBold, accent-soft fill + 1 px accent outline + check mark when active, `bg_hover` on hover. |
| Section label / separators | Uppercase 10.5 px SemiBold `text_tertiary`; 1 px `border_subtle` hairlines (menu separators have 4 px spacing). |
| Kbd (`kbd`) | 10.5 px Medium on `bg_subtle` with 1 px `border_subtle`, 3 px radius, 5×2 padding. |
| Menu / popup frame | `bg_elevated`, 1 px `border_subtle`, 6 px radius, 5 px inner margin, shadow offset [0,6] blur 18. |

**Contextual document controls**

- **Floating selection toolbar** (Visual): elevated card with shadow and 4×3 px margin containing 28 px icon buttons: Bold, Italic, Strikethrough, Inline code, Link. Positioned centred above the selection, clamped to the viewport, flipping below when there is not enough room above.
- **Slash menu**: 300 px wide elevated card anchored 6 px below the caret; search header with magnifier icon and “Type to filter blocks…” or the current query; hairline; scrollable list (max 300 px) of 36 px rows with 16 px icon in accent when selected, 13 px Medium label and 11 px tertiary hint; selected/hover rows use `bg_selected`/`bg_hover`.
- **Block menu**: 228 px elevated card with “TURN INTO” section, Paragraph/H1–H3/Bullet/Ordered/Task/Quote, separator, Duplicate, Move up/down (disabled at bounds), separator, Delete (trash icon).
- **Table toolbar**: full table-width 30 px `bg_subtle` bar with 1 px border and 6 px radius; 26 px icon buttons: insert row above/below (row glyph with arrow), delete row (`ROWS` glyph in the danger tone, soft-red hover), separator, insert column left/right, delete column (`COLUMNS` glyph in the danger tone), separator, left/center/right alignment (active alignment shown as an accent toggle). Destructive actions are visually distinct from the insert actions that appeared as look-alike `−` glyphs before; disabled states where not applicable (delete the header row, delete the only column).
- **Block gutter**: on hover, a faint 2×14 px accent tick at the text column edge and a 22 px `⋮⋮` handle 6 px to the left with `bg_hover` fill; while dragging, an accent 2 px insertion line across the column with a 3 px dot at its start.
- **Toasts**: bottom-right stack (max 4), elevated cards with warmth-coloured icon (info, success check-circle, warning), 12.5 px message, 20 px dismiss X, auto-dismiss ~3.8 s, shadow.

**Banners** above the document: `warning_soft` for external change / missing file with a warning/cloud icon, `danger_soft` for conflicts, `accent_soft` for “Recovered unsaved changes”; 12.5 px SemiBold title, 11.5 px secondary explanatory line, right-aligned Secondary buttons.

**Modals** (`egui::Modal` with dimmed backdrop): 340–460 px wide cards with 15–17 px SemiBold title, 12.5 px secondary body, Primary action (left) and Ghost/Danger alternatives (right). Modals stay open across frames until an action or Escape closes them. The Keyboard shortcuts and About windows are centred dialogs with a standard title bar. The crash-recovery prompt lists each snapshot in a `bg_subtle` 6 px-radius row with title, truncated path, Restore (Primary) and Discard (Ghost), plus “Discard all”.

**Icons:** `egui-phosphor` Regular (16 px in 28 px targets; 11–15 px in dense contexts), plus `phosphor` family helper. Consistent 1.5 px-stroke geometry throughout. The app icon (`scripts/make_icon.py`) is a bespoke warm-paper rounded tile with a folded page, ink “S” and persimmon underline/dot, generated to PNG/ICO/ICNS.

## 6. Motion and focus

Animations are subtle and functional: the switch knob eases (120 ms), button/row hover colours switch immediately (no fades that lag the pointer), scroll-to-target is a single programmatic jump (no inertial animation). Settings → Workspace → **Reduce motion** sets the global egui `animation_time` to zero so switches and any animated state snap directly to their final state (static first frame, no motion); the setting is persisted. The UI requests repaints only when work is pending (background parse, automation, toasts). Keyboard focus is visible on every custom control as an accent ring (`focus_ring` / per-widget logic). The primary text editor draws a 1.5 px accent caret.

## 7. Accessibility

- Warm text pairs are chosen for WCAG AA contrast on their surfaces: `text_primary` on `bg_editor` is ≈ 13:1 (light) and ≈ 12:1 (dark); `text_secondary` on panel ≈ 5.3:1 light and ≈ 6.5:1 dark; accent text on neutral ≈ 5:1 light and ≈ 7:1 dark; primary buttons use `text_on_accent` on the accent fill (≈ 5:1 light, ≈ 7.8:1 dark).
- All interactive controls are real egui widgets/responses, so they participate in AccessKit (enabled via eframe's `accesskit` feature) and can be reached and activated by keyboard. Menus, modals and the slash menu are keyboard operable (arrows/Enter/Esc; Tab moves focus in dialogs).
- State is never conveyed by colour alone: saved/unsaved has a dot plus text; active items have fills plus borders/underlines; disabled controls reduce contrast and reject interaction; errors have icon plus text.
- Text is never clipped by fixed boxes except where ellipsis is explicit; blocks wrap to the reading column; long paths are truncated with an ellipsis mid-hierarchy (path tooltip on tabs).
- High-DPI: all sizes are logical points; egui's native pixels-per-point scaling and font atlas render crisp text and vector icons at any DPI.

## 8. Theme sets and custom themes

**Shipped theme sets** (`themes.rs`, selectable under Settings → Appearance → Theme set, each with a light and a dark variant): Seemd (the default warm-paper pair), Solarized, Gruvbox, Nord, Catppuccin, Tokyo Night and GitHub. Each set is defined by a compact `ThemeSpec` (nine colours) and the full semantic `Palette` plus syntax colours are derived from it (`palette_from_spec`): hover/active/selection tints, accent soft/hover/pressed, borders, quote bar, table header, shadows, scrollbar and on-accent text (chosen from measured accent luminance). A preview swatch pair (light page + accent, dark page + accent) shows each set in the picker.

**Custom themes:** any `*.json` file in `<data dir>/themes/` (the folder is created automatically; `SEEMD_DATA_DIR` relocates it) is loaded at startup and appears in the Theme set list. A file holds one `ThemeSpec` or an array of them:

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
| Font registration and named families | `fonts.rs` |
| Custom controls and frames | `widgets.rs` |
| Dock styling and preset layouts | `workspace.rs` |
| Rich document rendering (type scale, colours, blocks) | `rich.rs` |
| App chrome (tabs, toolbar, sidebar, status, banners, modals, toasts) | `app_ui.rs`, `app.rs` |
| Settings, shortcuts, about windows | `settings_ui.rs` |
| Document views | `views/*.rs` |

When adding UI: pick tokens from `Palette`, sizes from `Metrics`/`TypographySettings`, icons from `egui_phosphor::regular`, primitives from `widgets.rs`; verify in both light and dark screenshots.
