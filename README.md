# LiltMD

![Folded paper L](assets/icons/liltmd-64.png)

[![CI](https://github.com/mokargas/liltmd/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/mokargas/liltmd/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/mokargas/liltmd)](https://github.com/mokargas/liltmd/releases/latest)
[![MIT license](https://img.shields.io/github/license/mokargas/liltmd)](LICENSE)

LiltMD is a native, GPU-accelerated Markdown editor and viewer for Windows, macOS and Linux, written in Rust with `egui`, `eframe` and `wgpu`. It combines the immediacy of a source editor, inline WYSIWYG editing and a fully rendered preview in one dockable workspace, all operating on a single authoritative, source-preserving document buffer.

No Electron, no Tauri, no WebView, no browser engine.

[Download the latest release](https://github.com/mokargas/liltmd/releases/latest) | [Changelog](CHANGELOG.md)

Version 0.1.0 shipped as **Seemd**. Its downloads still use that name. Close the old app before starting LiltMD so the two versions don't write to the same profile. LiltMD reuses the old profile in place unless a `liltmd` profile already exists. Set `LILTMD_DATA_DIR` to choose a separate folder.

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
- **Contextual WYSIWYG controls**: click any block to edit in place; floating selection toolbar, block drag handles, right-click/block menus, keyboard arrow reordering, a searchable `/` slash menu, direct table cell editing with row/column/alignment operations, task checkboxes and code/math editors.
- **Dockable workspace**: drag, dock, split, resize, tab and detach panes; six built-in presets (Default, Source, Split, WYSIWYG, Writing, Reading), user presets, persistent layout and reset-to-default.
- **File integrity**: drag-and-drop and native dialogs, recent files, atomic saves, crash-recovery snapshots, external-change detection with a conflict banner, unsaved-change protection and OS file associations.
- **Bespoke design system with room to make it yours**: warm paper surfaces, ink typography and a soft sage green accent by default; seven built-in theme sets (LiltMD, Solarized, Gruvbox, Nord, Catppuccin, Tokyo Night, GitHub) plus bring-your-own JSON themes; independent light/dark designs; bundled Fira Sans, Spectral and IBM Plex Mono; choose the document typeface (Serif / Sans / Mono), document size, reading width and density, and scale the interface (80–130%) and its chrome density (Compact / Regular / Roomy).

## Quick start

Requirements: Rust (`rustc` 1.89 or newer; developed and measured with 1.100), a C++ toolchain for the native dependencies, and on Linux the usual `eframe`/`wgpu` build packages (`libgtk-3-dev`, `libxkbcommon-dev`, `libxcb1-dev`, `libxcb-render0-dev`, `libxcb-shape0-dev`, `libxcb-xfixes0-dev`, `libwayland-dev`, `pkg-config`).

```bash
git clone https://github.com/mokargas/liltmd
cd liltmd
cargo run --locked -p liltmd-app -- README.md
```

This opens the current checkout in a native desktop window. Choose **Layout** > **Reading** to see the rendered Markdown. Omit `-- README.md` to start without specifying a file. Cargo builds the debug executable without installing `liltmd` on your `PATH`.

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
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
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
| Open Source / Visual / Preview / Outline pane | `Alt+1` / `Alt+2` / `Alt+3` / `Alt+4` |
| Toggle sidebar | `Ctrl+\` |
| Distraction-free (focus) mode | `F11` or `Ctrl+Shift+M` |
| Settings / keyboard help | `Ctrl+,` / `F1` |

In Settings → Appearance you can switch theme mode, choose a theme set or load your own from `<data dir>/themes/*.json` (with buttons to reload, save the current look as a template, or open the folder), adjust the interface scale and density, and pick the document typeface and sizes. Settings → Workspace controls toolbar visibility/position/groups and reduced motion.

On macOS the Command key is used in place of Ctrl.

**In the Visual editor:** click a heading or paragraph to edit it in place; select text to reveal the floating toolbar; type `/` on an empty line to open the slash menu (filter with arrows and Enter); click a block's left margin to open its menu (turn into, duplicate, move up/down, delete) or drag the handle to reorder; click a table cell to edit it (Tab/Enter move between cells, Esc finishes) and use the contextual table toolbar for rows, columns and alignment; click code or math blocks to edit their source; tick task checkboxes directly.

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
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md): measured startup, frame times, edit-to-preview latency and memory, plus methodology and limits.
- [docs/RETRO.md](docs/RETRO.md): stage-by-stage findings, defects found in screenshots and tests, and improvements made.
- [docs/DEPENDENCIES.md](docs/DEPENDENCIES.md): every direct dependency, license, rationale, evaluated-and-rejected crates, font licensing and reproducible builds.

## Packaging

- **Windows:** `packaging/windows/build-installer.ps1` always builds the portable zip and, when Inno Setup 6 (`ISCC.exe`) is available (or `-InstallInno` is passed to fetch it), compiles `liltmd.iss` into `liltmd-0.1.0-windows-x64-setup.exe`. The installer supports all-users or per-user (`/CURRENTUSER`) installation, Start Menu/Desktop shortcuts, and registers LiltMD as a complete Markdown handler: ProgID `LiltMD.Markdown` with icon and `"%1"` open command for `.md`, `.markdown`, `.mdown` and `.mkd`, `Applications\liltmd.exe` + `SupportedTypes` for the Explorer "Open with" list, and `RegisteredApplications`/`Capabilities` so LiltMD appears under Windows Default Apps. The previous handler for each extension is backed up and restored on uninstall.
- **macOS:** `bash packaging/macos/bundle.sh` produces `dist/LiltMD.app` (Info.plist with a `net.daringfireball.markdown` UTI and Editor document type, `.icns`, docs), a zip and a drag-to-Applications `.dmg` (`hdiutil`). Ad-hoc signing by default; set `CODESIGN_IDENTITY` and notarize for distribution.
- **Linux:** `bash packaging/linux/package.sh` produces `dist/liltmd-0.1.0-linux-x64.tar.gz`, a Debian/Ubuntu `.deb` (`dpkg-deb`, with `.desktop` entry, AppStream metainfo, all icon sizes and maintainer scripts) and an AppImage when `appimagetool` is on `PATH`.
- **CI:** `.github/workflows/ci.yml` runs formatting, Clippy with `-D warnings`, the full test suite, a release build and per-OS packaging on Windows, macOS and Linux, uploading artifacts.

See [docs/PACKAGING.md](docs/PACKAGING.md) for installer contents, registry/UTI details, what was verified on this machine and [docs/DEPENDENCIES.md](docs/DEPENDENCIES.md) for exact build instructions.

## Automation modes

The binary has built-in modes used for screenshots, QA and benchmarks:

```bash
liltmd --screenshot out.png --theme dark --demo default --preset wysiwyg
liltmd --screenshot out.png --theme dark --theme-family gruvbox --demo default
liltmd --screenshot out.png --theme light --ui-scale 1.25 --chrome-density 2 --demo default
liltmd --screenshot out.png --demo newdoc --theme light --type "Typed straight in"
liltmd --bench --open path/to/doc.md --preset reading --bench-out report.json
liltmd --version | --help
```

`--screenshot` renders the real UI, saves a PNG and exits. `--bench` drives 40 typed edits through the real parse pipeline and prints frame-time, latency and memory JSON. Benchmarks and screenshots use isolated defaults and never touch user preferences.

## License

LiltMD is released under the MIT License (see [LICENSE](LICENSE)). Bundled fonts (Fira Sans, Spectral, IBM Plex Mono) are licensed under the SIL Open Font License 1.1 and listed in [docs/DEPENDENCIES.md](docs/DEPENDENCIES.md), together with third-party crate licenses.
