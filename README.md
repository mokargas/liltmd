# LiltMD

![Folded paper L](assets/icons/liltmd-64.png)

[![CI](https://github.com/mokargas/liltmd/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mokargas/liltmd/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/mokargas/liltmd)](https://github.com/mokargas/liltmd/releases/latest)
[![MIT license](https://img.shields.io/github/license/mokargas/liltmd)](LICENSE)

LiltMD is a native, GPU-accelerated Markdown editor and viewer for Windows, macOS and Linux, written in Rust with `egui`, `eframe` and `wgpu`. It combines the immediacy of a source editor, inline WYSIWYG editing and a fully rendered preview in one dockable workspace, all operating on a single authoritative, source-preserving document buffer.

No Electron, no Tauri, no WebView, no browser engine.

[Download the latest release](https://github.com/mokargas/liltmd/releases/latest) | [Changelog](CHANGELOG.md)

<p align="center">
  <img src="docs/screenshots/light-visual.png" alt="LiltMD light theme: visual editor with outline sidebar" width="49%">
  <img src="docs/screenshots/dark-visual.png" alt="LiltMD dark theme: visual editor" width="49%">
  <img src="docs/screenshots/light-settings.png" alt="LiltMD settings: theme sets, interface scale and density" width="49%">
  <img src="docs/screenshots/theme-gruvbox-dark.png" alt="LiltMD with the Gruvbox dark theme set" width="49%">
</p>

## Highlights

- **One source-preserving document**: a Rope-backed buffer (`liltmd-core`) that never re-serializes Markdown. Every edit is a minimal, validated splice; untouched bytes stay byte-identical, including CRLF endings, trailing spaces, front matter and unsupported syntax.
- **Three synchronized views**: **Source** (syntax highlighting, line numbers, wrapping), **Visual** (inline WYSIWYG editing) and **Preview** (read-only rendering), each independently dockable, split, tabbed or detached, with synchronized scrolling and shared undo/redo.
- **Native rich rendering**: real bold/italic faces, tables, task lists, blockquotes, footnotes, YAML front matter, fenced code with syntax highlighting, and native LaTeX math and Mermaid diagrams drawn with the GPU painter.
- **Contextual WYSIWYG controls**: edit text, tables, code and math in place. Select text for formatting, type `/` for commands or drag a block handle to reorder. Edit unsupported syntax in Source.
- **Dockable workspace**: drag, dock, split, resize, tab and detach panes; six built-in presets (Default, Source, Split, WYSIWYG, Writing, Reading), user presets, persistent layout and reset-to-default.
- **File integrity**: drag-and-drop and native dialogs, recent files, atomic saves, crash-recovery snapshots, external-change detection with a conflict banner, unsaved-change protection and OS file associations.
- **Bespoke design system with room to make it yours**: warm paper surfaces, ink typography and a soft sage green accent by default; seven built-in theme sets (LiltMD, Solarized, Gruvbox, Nord, Catppuccin, Tokyo Night, GitHub) plus bring-your-own JSON themes; independent light/dark designs; bundled Fira Sans, Spectral and IBM Plex Mono; choose the document typeface (Serif / Sans / Mono), document size, reading width and density, and scale the interface (80–130%) and its chrome density (Compact / Regular / Roomy).

## Quick start

Use the latest stable Rust and a C++ toolchain for the native dependencies. On Linux, install the [build packages](docs/DEPENDENCIES.md#reproducible-builds) first.

```bash
git clone https://github.com/mokargas/liltmd
cd liltmd
cargo run --locked -p liltmd-app -- README.md
```

This opens `README.md` in a native desktop window. Choose **Layout** > **Reading** to see the rendered Markdown. Omit `-- README.md` to start without specifying a file. Cargo builds the debug executable without installing `liltmd` on your `PATH`.

To preview with separate settings and recovery drafts, run this in a fresh PowerShell window from the repository root:

```powershell
$env:LILTMD_DATA_DIR = "$PWD\target\local-preview"
cargo run --locked -p liltmd-app -- README.md
```

The override lasts for that shell. It isolates preferences and backups, not the documents you edit. Save any work you want to keep outside `target`, which `cargo clean` removes.

On Windows, if Cargo reports access denied while replacing `liltmd.exe`, save your work and close the window running that executable. The debug build uses `target\debug\liltmd.exe`, so you can leave the release build open.

To build and run the release version:

```bash
cargo build --locked --release -p liltmd-app
./target/release/liltmd README.md  # Windows: .\target\release\liltmd.exe README.md
```

Run the test suite and lints:

```bash
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

## Usage

| Action | Shortcut |
| --- | --- |
| New / open / save / save as | `Ctrl+N` / `Ctrl+O` / `Ctrl+S` / `Ctrl+Shift+S` |
| Close tab / next tab / previous tab | `Ctrl+W` / `Ctrl+Tab` / `Ctrl+Shift+Tab` |
| Undo / redo | `Ctrl+Z` / `Ctrl+Y` (or `Ctrl+Shift+Z`) |
| Bold / italic / strikethrough / inline code / link | `Ctrl+B` / `Ctrl+I` / `Ctrl+Shift+X` / `Ctrl+E` / `Ctrl+K` |
| Heading 1–6 / paragraph | `Ctrl+1`…`Ctrl+6` / `Ctrl+0` |
| Find / find & replace | `Ctrl+F` / `Ctrl+H` |
| Open Source / Visual / Preview / Outline / Find | `Alt+1` / `Alt+2` / `Alt+3` / `Alt+4` / `Alt+5` |
| Toggle sidebar | `Ctrl+\` |
| Distraction-free (focus) mode | `F11` or `Ctrl+Shift+M` |
| Settings / keyboard help | `Ctrl+,` / `F1` |

In **Settings**, use **Appearance** for themes, interface scale and density. Load custom themes from `<data dir>/themes/*.json`. Under **Typography & reading**, choose the document typeface, size and reading width. **Source editor** has its own font size, wrapping and line numbers. **Workspace** controls the toolbar and reduced motion.

On macOS the Command key is used in place of Ctrl.

**In the Visual editor:** click a heading or paragraph to edit it. Type `/` on an empty line, type to filter commands, then use the arrow keys and Enter to choose one. Drag a block handle or focus it and press `Alt+Up` or `Alt+Down` to reorder. In a table, click a cell to edit, use Tab or Enter to move between cells and Esc to finish. The table toolbar controls rows, columns and alignment.

**Files:** drop files onto the window to open them. Saves are atomic (temp file + fsync + rename). Dirty documents are snapshotted to a recovery store every ~1.2 s and offered for restore after a crash. Changes made to the file by other programs are detected and surfaced with a non-destructive banner.

## Repository layout

```
crates/
  liltmd-core/     Engine-independent document model: Rope buffer, transactions,
                  comrak block model, inline spans, highlighter, search, files,
                  recovery. No egui dependency.
  liltmd-render/   Native egui renderers for LaTeX math and Mermaid diagrams.
  liltmd-app/      eframe/wgpu desktop shell: design system, docking, document
                  tabs, source/visual/preview views, outline, find, settings,
                  packaging-facing CLI and automation.
assets/           Bundled OFL fonts and generated app icons.
docs/             Architecture, design system, testing, performance, retro,
                  dependency licenses and screenshots.
packaging/        Windows (Inno Setup / portable zip), macOS (.app bundle),
                  Linux (tarball / .desktop).
scripts/          Icon generator and benchmark helper scripts.
.github/          CI: lint, test, release build and packaging matrix.
```

## Documentation

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): crates, document model, edit protocol, view architecture, synchronization, persistence, recovery and threading.
- [docs/DESIGN.md](docs/DESIGN.md): visual identity, design tokens, typography, components, interaction states and accessibility.
- [docs/TESTING.md](docs/TESTING.md): workspace tests, Markdown fixtures, scripted keyboard and pointer input, [reference screenshots](docs/screenshots/), and manual checks.
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md): measured startup, frame times, edit-to-parse latency and memory, plus methodology and limits.
- [docs/RETRO.md](docs/RETRO.md): stage-by-stage findings, defects found in screenshots and tests, and improvements made.
- [docs/DEPENDENCIES.md](docs/DEPENDENCIES.md): every direct dependency, license, rationale, evaluated-and-rejected crates, font licensing and reproducible builds.

## Packaging

The [latest release](https://github.com/mokargas/liltmd/releases/latest) includes `SHA256SUMS` and these downloads:

| Platform | Downloads |
| --- | --- |
| Windows x64 | Installer or portable ZIP |
| macOS on Apple silicon | DMG or ZIP |
| Linux x64 | Debian package or `.tar.gz` archive |

For local builds, file associations and release checks, see the [packaging guide](docs/PACKAGING.md).

## Automation modes

Run these examples with `liltmd` on your `PATH`, or replace `liltmd` with the path to the executable you built:

```bash
liltmd --screenshot out.png --theme dark --demo default --preset wysiwyg
liltmd --screenshot out.png --theme dark --theme-family gruvbox --demo default
liltmd --screenshot out.png --theme light --ui-scale 1.25 --chrome-density 2 --demo default
liltmd --screenshot out.png --demo newdoc --theme light --type "Typed straight in"
liltmd --bench --open README.md --preset reading --bench-out report.json
liltmd --version
liltmd --help
```

`--screenshot` saves a PNG of the app and exits. `--bench` applies 40 scripted edits and reports frame times, edit-to-parse latency and memory use. `--bench-out` saves the JSON report even when the Windows release build has no console. Both modes use isolated defaults instead of your preferences.

## License

LiltMD is released under the MIT License (see [LICENSE](LICENSE)). Bundled fonts (Fira Sans, Spectral, IBM Plex Mono) are licensed under the SIL Open Font License 1.1 and listed in [docs/DEPENDENCIES.md](docs/DEPENDENCIES.md), together with third-party crate licenses.
