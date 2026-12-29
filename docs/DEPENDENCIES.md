# LiltMD Dependencies and Licensing

LiltMD is distributed under the MIT License (see [`LICENSE`](../LICENSE)).
This document records the direct dependencies, the bundled fonts, the
transitive license landscape, and how to reproduce a release build.

- Project version: `0.4.0`
- Rust toolchain: current stable, tested with `1.100` (see [Reproducible builds](#reproducible-builds))
- Dependency versions below reflect the committed `Cargo.lock` at the time of
  writing. `Cargo.lock` is the source of truth for exact versions.

## Workspace crates

| Crate | License | Responsibility |
| --- | --- | --- |
| `liltmd-core` | MIT | Engine-independent Markdown document model, rope-backed text buffer, parsing, transactions and persistence. |
| `liltmd-render` | MIT | Native `egui` renderers for math and Mermaid diagrams. |
| `liltmd-app` | MIT | Desktop shell (`eframe`/`wgpu`), editor and preview UI, CLI entry point (`liltmd` binary). |

## Direct third-party dependencies

### Desktop shell and UI

| Crate | Version | License | Used by | Purpose and why it was chosen |
| --- | --- | --- | --- | --- |
| `eframe` | 0.38.1 | MIT OR Apache-2.0 | `liltmd-app` | Native windowing, input, clipboard and GPU rendering for the desktop app. Selected for its first-class `wgpu` backend (Vulkan/Metal/DX12) and cross-platform support. Enabled features: `accesskit`, `clipboard`, `default_fonts`, `links`, `system_fonts`, `wgpu`, `wayland`, `x11`; default features are disabled to keep the dependency surface small. |
| `egui` | 0.38.1 | MIT OR Apache-2.0 | `liltmd-render` | Immediate-mode GUI toolkit. Used directly by the math and Mermaid renderers and shared with `eframe` so the whole app uses one UI stack and one font/atlas pipeline. |
| `egui_dock` | 0.23.0 | MIT | `liltmd-app` | Dockable tabs and split panes for editor, preview and side panels. Chosen for native egui look, drag-to-dock ergonomics and `serde` layout persistence (`features = ["serde"]`). |
| `egui_extras` | 0.38.1 | MIT OR Apache-2.0 | `liltmd-app` | Image loading (`image` feature) for standalone images in the rendered preview, and `install_image_loaders`. Chosen because it is the official egui companion crate and shares the same version as `eframe`. |
| `egui-phosphor` | 0.15.0 | MIT OR Apache-2.0 | `liltmd-app` | Phosphor icon font bindings (`regular`, `fill`) for toolbar and panel icons. Chosen for consistent, crisp iconography without shipping bitmap icon sets. |
| `rfd` | 0.18.0 | MIT | `liltmd-app` | Native file open/save dialogs on Windows, macOS and Linux (GTK/XDG portal). Chosen so file picking matches each platform instead of emulating a dialog in egui. |

### Markdown, text and highlighting

| Crate | Version | License | Used by | Purpose and why it was chosen |
| --- | --- | --- | --- | --- |
| `comrak` | 1.4.0 | BSD-2-Clause | `liltmd-core` | CommonMark + GitHub Flavored Markdown parser and AST (tables, task lists, strikethrough, autolinks, footnotes). Chosen as the authoritative block/inline parser for the document model. Built with `default-features = false` to avoid unused syntax-extension dependencies. |
| `pulldown-cmark` | 0.13.6 | MIT | `liltmd-core`, `liltmd-app` | Fast pull parser with exact byte-offset ranges, used for inline spans (`liltmd_core::inline`) that drive visual-editor styling, markers and click mapping. Chosen alongside comrak (block model) for its precise source ranges. Built with `default-features = false`. |
| `ropey` | 1.6.1 | MIT | `liltmd-core` | Rope text buffer providing O(log n) edits and cheap snapshots for large documents. Chosen over `String`/gap buffers to keep undo/redo transactions and cursor mapping efficient. |
| `syntect` | 5.3.0 | MIT | `liltmd-core`, `liltmd-app` | Syntax highlighting for fenced code blocks and editor tokens. Chosen for its bundled Sublime syntax/theme definitions and mature Rust API. Built with `default-features = false` and `features = ["default-fancy"]`. |
| `regex` | 1.13.2 | MIT OR Apache-2.0 | `liltmd-core` | Regular-expression support for Markdown extensions and text utilities. Chosen as the standard, linear-time-safe Rust regex engine. |

### Application infrastructure

| Crate | Version | License | Used by | Purpose and why it was chosen |
| --- | --- | --- | --- | --- |
| `serde` | 1.0.230 | MIT OR Apache-2.0 | `liltmd-core`, `liltmd-app` | Serialization/deserialization derives for settings, themes and persisted state. The de facto Rust serialization framework. |
| `serde_json` | 1.0.157 | MIT OR Apache-2.0 | `liltmd-core`, `liltmd-app` | JSON persistence for configuration and dock layout snapshots. Chosen for human-readable, forward-compatible state files. |
| `thiserror` | 2.0.24 | MIT OR Apache-2.0 | `liltmd-core` | Ergonomic, typed error enums for the document core. Chosen over `anyhow` so library callers can match on concrete error variants. |
| `dirs` | 6.0.0 | MIT OR Apache-2.0 | `liltmd-core`, `liltmd-app` | Platform config/data directories (`APPDATA`, `Library/Application Support`, XDG). Chosen for a tiny, well-maintained cross-platform API. |
| `crossbeam-channel` | 0.5.17 | MIT OR Apache-2.0 | `liltmd-app` | Multi-producer/multi-consumer channels that move parse, render and file results from worker threads to the UI thread without blocking the frame loop. Chosen for performance and a simple API. |
| `semver` | 1.0.28 | MIT OR Apache-2.0 | `liltmd-app` | Semantic-version parsing and ordering for release tags and installed-version comparison. Chosen as the standard Rust implementation and because it serializes with `serde`, so cached release metadata persists with preferences. |
| `ureq` | 3.6.1 | MIT OR Apache-2.0 | `liltmd-app` | Lightweight blocking HTTP client for the background release check. Built with `default-features = false` and `features = ["rustls"]` to use TLS without OpenSSL; the worker thread applies a timeout, disables redirects, sends a static user agent and caps the response body. |
| `image` | 0.25.10 | MIT OR Apache-2.0 | `liltmd-app` | PNG encoding of UI screenshots (automation/QA mode) and decoding of the window icon. Chosen with `default-features = false` and `features = ["png"]` so only the required codec is compiled in. |
| `log` | 0.4.35 | MIT OR Apache-2.0 | `liltmd-app` | Logging facade used throughout the app. Chosen as the ecosystem-standard logging API. |
| `env_logger` | 0.11.13 | MIT OR Apache-2.0 | `liltmd-app` | Logging backend controlled by `RUST_LOG`. Chosen so debug output can be enabled without recompiling. |
| `tempfile` | 3.27.0 | MIT OR Apache-2.0 | `liltmd-core`, `liltmd-app` (dev-dependencies) | Temporary files and directories in unit tests. Test-only; not linked into release binaries. |


## Evaluated but not adopted

| Crate | Outcome |
| --- | --- |
| `egui_commonmark` 0.27 | Prototyped for the Preview pane. It is a solid CommonMark/GFM renderer, but it renders through egui `RichText`, which cannot select the bundled bold/italic faces or control line height, so bold text is only recoloured and tables/quotes cannot follow the LiltMD design tokens closely. It was replaced by the shared native rich-text engine in `liltmd-app/src/rich.rs` built directly on `pulldown-cmark` + the block model, which gives real bold/italic typography, custom tables, per-block scroll anchors and virtualization. `egui_commonmark` was removed from the dependency graph. |
| `egui_tiles` | Evaluated for docking; `egui_dock` was chosen because it provides tabbed splits, drag-to-dock, floating window surfaces (detached panes) and serde layout persistence out of the box. |

## Bundled fonts

The app bundles five typefaces under `assets/fonts/`. All are licensed
under the **SIL Open Font License 1.1 (OFL-1.1)**, which permits bundling and
redistribution with software. The full license texts ship next to the fonts:

| Family | Files | License | Copyright / source |
| --- | --- | --- | --- |
| Geist | `Geist-Regular.ttf`, `Geist-Medium.ttf`, `Geist-SemiBold.ttf`, `Geist-Bold.ttf`, `Geist-Italic.ttf` | SIL OFL 1.1: `assets/fonts/OFL-Geist.txt` | Copyright 2024 The Geist Project Authors. [Google Fonts](https://github.com/google/fonts/tree/0d11d80dc5c949c0c8e6157fd18d79d6f786c334/ofl/geist). Default interface font and optional document typeface. |
| Source Sans 3 | `SourceSans3-Regular.ttf`, `SourceSans3-Medium.ttf`, `SourceSans3-Semibold.ttf`, `SourceSans3-Bold.ttf`, `SourceSans3-It.ttf` | SIL OFL 1.1: `assets/fonts/OFL-SourceSans3.txt` | Copyright 2010-2022 Adobe. [Release 3.052R](https://github.com/adobe-fonts/source-sans/tree/3.052R/TTF). Compact interface alternative. |
| Fira Sans | `FiraSans-Regular.ttf`, `FiraSans-Medium.ttf`, `FiraSans-SemiBold.ttf`, `FiraSans-Bold.ttf`, `FiraSans-Italic.ttf`, `FiraSans-MediumItalic.ttf` | SIL OFL 1.1: `assets/fonts/OFL-FiraSans.txt` | Copyright (c) 2012-2015, The Mozilla Foundation and Telefonica S.A. Source: `google/fonts` (`ofl/firasans`). |
| Spectral | `Spectral-Regular.ttf`, `Spectral-Medium.ttf`, `Spectral-SemiBold.ttf`, `Spectral-Bold.ttf`, `Spectral-Italic.ttf`, `Spectral-BoldItalic.ttf` | SIL OFL 1.1: `assets/fonts/OFL-Spectral.txt` | Copyright 2017 The Spectral Project Authors (https://github.com/productiontype/Spectral). Source: `google/fonts` (`ofl/spectral`). |
| IBM Plex Mono | `IBMPlexMono-Regular.ttf`, `IBMPlexMono-Medium.ttf`, `IBMPlexMono-SemiBold.ttf`, `IBMPlexMono-Bold.ttf`, `IBMPlexMono-Italic.ttf` | SIL OFL 1.1: `assets/fonts/OFL-IBMPlexMono.txt` | Copyright (c) 2017 IBM Corp. (Reserved Font Name "Plex"). Source: `google/fonts` (`ofl/ibmplexmono`). |

Notes:

- The OFL permits use, study, modification and redistribution of the fonts as
  part of a larger work. The license texts are redistributed alongside the fonts.
- Geist uses static instances of the linked variable fonts. We used
  `fontTools.varLib.instancer` 4.59.0 with `--no-recalc-timestamp --update-name-table`
  at weights 400, 500, 600 and 700 for upright text and 400 for italic.
- `eframe`'s `default_fonts` feature pulls in `epaint_default_fonts` 0.38.1,
  which carries `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`. Those
  fonts are only fallbacks for glyphs not covered by the bundled families; the
  Ubuntu Font Licence allows redistribution of the font files.
- The icon set in `assets/icons/` is original work generated deterministically
  by `scripts/make_icon.py` and is covered by the project MIT license.

## Transitive dependencies

`cargo metadata --locked --format-version 1` resolves **513 packages**:
the 3 workspace crates plus **510 third-party crates** across all targets.
The graph is dominated by permissive licenses:

| License expression | Packages |
| --- | ---: |
| `MIT OR Apache-2.0` | 232 |
| `MIT` | 112 |
| `Apache-2.0 OR MIT` | 51 |
| `Unicode-3.0` | 18 |
| `MIT/Apache-2.0` | 16 |
| `Zlib OR Apache-2.0 OR MIT` | 13 |
| `Apache-2.0` | 12 |
| `Unlicense OR MIT` | 8 |
| `MIT OR Apache-2.0 OR Zlib` | 6 |
| `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | 5 |
| `Zlib` | 4 |
| Other expressions, including BSD, ISC, MPL-2.0 and combined font and TLS licenses | 36 |

Non-dual / notable transitive licenses worth knowing about:

- Update checks use `rustls` (Apache-2.0 OR ISC OR MIT) and `webpki-roots`
  (CDLA-Permissive-2.0). The Windows build uses `aws-lc-rs` and `aws-lc-sys`.
  Their combined terms include ISC, Apache-2.0, MIT and BSD-3-Clause. Retain
  the upstream copyright and license notices when redistributing. `ring`
  (Apache-2.0 AND ISC) is also in the lockfile.
- `option-ext` 0.2.0: **MPL-2.0** (pulled in by `dirs`). File-level copyleft;
  unmodified use in a larger work is permitted.
- `self_cell` 1.3.0: `Apache-2.0 OR GPL-2.0-only`; LiltMD relies on the
  Apache-2.0 option.
- `clipboard-win` 5.5.1 and `error-code` 3.4.0: **BSL-1.0** (Boost Software
  License, permissive).
- `libloading` 0.8.9: **ISC**.
- `comrak` 1.4.0: **BSD-2-Clause** (direct dependency).
- `r-efi` 7.2.0: `MIT OR Apache-2.0 OR LGPL-2.1-or-later`; LiltMD relies on
  the MIT/Apache-2.0 options.
- `epaint_default_fonts` 0.38.1: `(MIT OR Apache-2.0) AND OFL-1.1 AND
  Ubuntu-font-1.0`.
- `unicode-*` crates: `Unicode-3.0` (and `Unicode-DFS-2016` for
  `finl_unicode`), permissive Unicode data licenses.

Because many crates are dual-licensed `MIT OR Apache-2.0`, LiltMD elects the
MIT option where a choice exists, matching the project license. No dependency
is GPL-only or AGPL.

## Reproducible builds

- **Native tools:** Install a C compiler and CMake for AWS-LC. On Windows,
  install NASM if your build requires assembling the native sources.
- **Toolchain:** Use current stable Rust, as CI does. The workspace declares
  `rust-version = "1.89"`, but that version cannot build the locked app.
  For example, `eframe` pulls in `parlance` 0.1.2, which requires Rust 1.96.
  The local tests and measurements used Rust 1.100.
- **Linux:** On Ubuntu, install a C++ toolchain and the development packages
  used by [CI](../.github/workflows/ci.yml):

  ```sh
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends build-essential pkg-config \
    libgtk-3-dev libxkbcommon-dev libxcb1-dev libxcb-render0-dev \
    libxcb-shape0-dev libxcb-xfixes0-dev libwayland-dev libssl-dev \
    libudev-dev libfontconfig1-dev
  ```

- **Locked dependencies:** `Cargo.lock` is committed. Always build releases
  with `--locked` so the resolved graph matches this document:

  ```sh
  cargo build --release --locked -p liltmd-app
  ```

  This produces `target/release/liltmd` (`liltmd.exe` on Windows). The release
  profile uses `opt-level = 3`, thin LTO, 4 codegen units, symbol stripping and
  `panic = "abort"`.
- **Offline builds:** vendor the exact locked dependency set and point Cargo at
  it:

  ```sh
  cargo vendor --locked vendor
  mkdir -p .cargo
  cat > .cargo/config.toml <<'EOF'
  [source.crates-io]
  replace-with = "vendored-sources"

  [source.vendored-sources]
  directory = "vendor"
  EOF

  cargo build --release --offline --locked -p liltmd-app
  ```

- **Icons:** `python scripts/make_icon.py` uses Pillow to draw the folded paper L
  at four times the target size, then downsamples it with LANCZOS. It writes and
  verifies the PNG, ICO, and ICNS files in `assets/icons/`. Building the app
  uses the checked-in icons and does not require Pillow.
- **Packaging:** each platform script consumes only files from the repository
  plus the release binary:
  - Windows: `pwsh packaging/windows/build-installer.ps1` (Inno Setup, or a
    portable zip fallback) -> `dist/`.
  - macOS: `bash packaging/macos/bundle.sh` -> `dist/LiltMD.app`,
    `dist/liltmd-0.4.0-macos-<arch>.zip` and `dist/liltmd-0.4.0-macos-<arch>.dmg`.
  - Linux: `bash packaging/linux/package.sh` -> `dist/liltmd-0.4.0-linux-<arch>.tar.gz`,
    `dist/liltmd_0.4.0_<debarch>.deb` when `dpkg-deb` is available, and an
    AppImage when `appimagetool` is already installed.

## Verification

To audit licenses yourself, generate the full resolved graph and inspect the
`license` field of every package:

```sh
cargo metadata --format-version 1 --locked > metadata.json
python3 - <<'PY'
import json

with open("metadata.json", encoding="utf-8") as handle:
    packages = json.load(handle)["packages"]

for package in sorted(packages, key=lambda p: p["name"].lower()):
    print(f"{package['name']} {package['version']}: {package.get('license') or 'UNKNOWN'}")
PY
```

- The CI workflow (`.github/workflows/ci.yml`, job `licenses`) runs the same
  `cargo metadata` query and uploads a `third-party-licenses` artifact with a
  complete package and license table. Run `cargo metadata --locked --format-version 1 | python scripts/check_licenses.py` to reproduce it. Missing licenses and expressions outside the reviewed set fail the job.
- When adding or upgrading a dependency, update this file and confirm the
  license is compatible with MIT distribution. Prefer `MIT`, `Apache-2.0`,
  `MIT OR Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `Zlib`,
  `Unlicense`, `BSL-1.0` or `MPL-2.0`; avoid GPL/AGPL-only crates.
