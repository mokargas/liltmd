# Performance

This document reports what was measured on the development machine, how it was measured, what the numbers mean, and where the limits are. Targets: **60+ FPS (frame time under 16 ms)** and **under 16 ms edit-to-preview latency** for typical documents, no UI stalls on large documents, with evidence. Numbers below are from the `--bench` harness driving the real release binary through the real edit → parse → render pipeline.

## 1. Methodology

```bash
cargo build --locked --release -p liltmd-app
target/release/liltmd --bench --open doc.md --preset wysiwyg --bench-out report.json
```

- **Startup** (`startup_ms`): wall time from process start to the first rendered frame being submitted (`Instant` at process start until the first `App::ui` finishes).
- **Frame times** (`frame_ms_*`): wall time spent inside `eframe::App::ui` per frame (not GPU present time or vsync wait), recorded for every frame from startup through the measurement window (85–213 frames), reported as p50/p90/p99/max.
- **Edit-to-parse latency** (`edit_to_parse_ms_*`): the time from applying a one-byte edit at the end of the document until the matching parse is available to the views, not until the next paint. The harness waits for each parse before issuing the next edit. For larger documents this includes the hand-off to the `liltmd-parse` worker and acceptance of its result. Current runs require 40 samples.
- **Memory** (`memory_mb`): process working set (RSS) at report time: Windows `GetProcessMemoryInfo`, Linux `/proc/self/status` `VmRSS`; not collected on macOS (reports 0).
- **Documents:** `bench-large.md`: 160 KB, 4,305 lines, 1,465 blocks (500 sections mixing headings, paragraphs with inline bold/italic/code/links, bullet lists, tables, Rust code blocks and quotes; 100 Rust code blocks). `bench-huge.md`: 1.6 MB, 43,041 lines, 14,650 blocks (the same content repeated 10x). Both are produced deterministically by `scripts/gen_bench_docs.py`.
- **Machine:** Windows 11 x64 desktop with a discrete GPU (Vulkan backend via wgpu), release build (`lto = "thin"`, `codegen-units = 4`, `opt-level = 3`), warm file cache, run through `scripts/bench.ps1`. These are single-run harness numbers from one machine; they are evidence of the order of magnitude and of the absence of stalls, not a cross-hardware guarantee.

## 2. Results

These are the recordings from the final release build (JSON kept in `scripts/bench-results/`). `frame_max_index` is the frame on which the maximum occurred; in every run it is frame 0, the first paint.

### 2.1 Frame times inside the UI loop

| Benchmark | Document | Preset | Frame p50 (ms) | Frame p90 (ms) | Frame p99 (ms) | Frame max (ms) | Max frame idx |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |
| `large-wysiwyg` | 160 KB / 4,305 lines / 1,465 blocks | WYSIWYG preset (Visual + Preview) | 1.95 | 4.62 | 11.10 | 32.31 | 0 |
| `large-source` | 160 KB / 4,305 lines | Source preset | 11.87 | 14.36 | 28.85 | 65.86 | 0 |
| `large-reading` | 160 KB / 4,305 lines | Reading preset (Preview only) | 1.19 | 4.08 | 5.83 | 26.80 | 0 |
| `large-split` | 160 KB / 4,305 lines | Split preset (Source + Preview) | 13.13 | 18.95 | 24.33 | 58.06 | 0 |
| `huge-wysiwyg` | 1.6 MB / 43,041 lines / 14,650 blocks | WYSIWYG preset | 10.61 | 12.75 | 17.29 | 43.29 | 0 |
| `huge-reading` | 1.6 MB / 43,041 lines | Reading preset | 3.55 | 5.98 | 8.72 | 28.46 | 0 |

### 2.2 Edit-to-preview latency

| Benchmark | Document | Preset | Edit→parse p50 (ms) | Edit→parse p95 (ms) | Samples |
| --- | --- | --- | ---: | ---: | ---: |
| `large-wysiwyg` | 160 KB / 4,305 lines | WYSIWYG preset | 3.05 | 3.47 | 40 |
| `large-source` | 160 KB / 4,305 lines | Source preset | 2.95 | 3.31 | 40 |
| `large-reading` | 160 KB / 4,305 lines | Reading preset | 3.20 | 3.67 | 40 |
| `large-split` | 160 KB / 4,305 lines | Split preset | 2.85 | 3.72 | 40 |
| `huge-wysiwyg` | 1.6 MB / 43,041 lines | WYSIWYG preset | 73.89 | 78.23 | 40 |
| `huge-reading` | 1.6 MB / 43,041 lines | Reading preset | 80.33 | 81.42 | 40 |

### 2.3 Startup and memory

| Benchmark | Document | Preset | Startup (ms) | RSS (MiB) | Frames measured |
| --- | --- | --- | ---: | ---: | ---: |
| `large-wysiwyg` | 160 KB | WYSIWYG | 544 | 251 | 85 |
| `large-source` | 160 KB | Source | 520 | 274 | 85 |
| `large-reading` | 160 KB | Reading | 542 | 247 | 85 |
| `large-split` | 160 KB | Split | 519 | 280 | 85 |
| `huge-wysiwyg` | 1.6 MB | WYSIWYG | 600 | 294 | 197 |
| `huge-reading` | 1.6 MB | Reading | 585 | 303 | 191 |

Debug-build screenshot runs (not representative of latency, included for scale): 11-frame capture runs average 1.0–6.5 ms per frame inside `App::ui` at 1360×860 on the small demo documents, with startup-to-first-frame around 590 ms.

## 3. Interpretation against the targets

- **60+ FPS (≤ 16.7 ms/frame):** met at p50 and p90 for WYSIWYG, Reading and Source on the 160 KB document, and at p90 for both 1.6 MB configurations. Two configurations on the 160 KB document exceed 16.7 ms at p90 or p99: Split is 18.95 ms at p90 (13.13 ms median) and Source is 28.85 ms at p99 (its p90 is 14.36 ms). In those presets, the visible text is held by a single `egui::TextEdit` whose layout is rebuilt for the visible text on change and when scrolling exposes new content; the 100 Rust code blocks in this document are also syntect-highlighted in the full-document source job. WYSIWYG and Reading, which render only the blocks near the viewport, stay comfortably inside budget at p99 (11.1 ms and 5.8 ms at 160 KB; 17.3 ms and 8.7 ms at 1.6 MB).
- **The single slow frame is always the first one:** `frame_max_index` is 0 in all six runs. Frame 0 lays out the initial document (all 100 code blocks highlighted for the first time in Source/Split, first paint of the visible blocks in Visual/Preview, egui/wgpu warm-up). After that, the slowest frame on the 160 KB document is bounded by the p99 figures above, and on the 1.6 MB document no frame after frame 0 exceeds the p99 plus a few milliseconds.
- **Under 16 ms edit-to-preview:** met with a wide margin for the 160 KB document (p95 3.3–3.7 ms) in every preset. For the 1.6 MB document the full parse takes 74–81 ms and runs on the `liltmd-parse` worker thread: the UI keeps rendering and scrolling during that time (frames remain 3–13 ms p50), and the views update when the worker's result for the current revision arrives. This is the intended behaviour for very large documents (see limits).
- **No stalls on large documents:** the 1.6 MB stress run shows no main-thread stall after the first paint; scrolling and editing never block the UI thread.
- **Memory:** 247–303 MiB RSS for documents of 160 KB–1.6 MB, dominated by the egui/wgpu stack, font atlas and glyph cache; document storage is a Rope (a few MB at most) and parsed models are recycled per revision.

### 3.1 Re-measurement after the bug-hunt round

After the interaction fixes and cache improvements - full results are in `scripts/bench-results/` - the same six benchmark runs gave:

| Benchmark | Frame p50 (ms) | Frame p90 (ms) | Frame p99 (ms) | Edit→parse p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| `large-wysiwyg` | 1.83 | 4.57 | 9.99 | 3.60 |
| `large-source` | 10.94 | 14.38 | 28.14 | 3.26 |
| `large-reading` | 1.10 | 4.26 | 5.76 | 4.00 |
| `large-split` | 13.04 | 17.01 | 25.00 | 3.27 |
| `huge-wysiwyg` | 8.69 | 13.10 | 14.97 | 74.42 |
| `huge-reading` | 2.43 | 6.09 | 8.21 | 80.58 |

Run-to-run variation on this machine is roughly ±10–25% on p90/p99 for the source presets and under 10% for WYSIWYG/Reading p50; the worst frame is frame 0 in every run.

A follow-up run after adding the source galley cache (see `docs/RETRO.md`) gave `large-source` p50 7.75 / p90 15.16 / p99 23.19 ms and `large-split` p50 9.71 / p90 15.75 / p99 25.56 ms: idle and scrolling frames in the source presets no longer rebuild the Markdown layout, while edit frames (which still re-lay-out the changed text) set the tail.

After moving recovery snapshots to a background worker and caching per-block source styling (final numbers in `scripts/bench-results/`):

| Benchmark | Frame p50 (ms) | Frame p90 (ms) | Frame p99 (ms) | Frame max (ms) | Edit→parse p95 (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `large-wysiwyg` | 1.67 | 4.53 | 10.08 | 32.32 | 3.33 |
| `large-source` | 6.61 | 11.62 | 20.62 | 53.65 | 3.26 |
| `large-reading` | 1.07 | 4.81 | 6.92 | 28.97 | 4.49 |
| `large-split` | 9.86 | 13.21 | 23.16 | 59.39 | 3.38 |
| `huge-wysiwyg` | 8.27 | 12.32 | 17.33 | 39.69 | 74.93 |
| `huge-reading` | 2.31 | 5.86 | 6.85 | 29.89 | 81.02 |

Source p50 is now ~6.6 ms (from 10.9 ms before caching) and Split p90 13.2 ms; the remaining source-preset tail is the full-document text layout on edit frames, measured at ~2 ms layout + ~0.3 ms cached job assembly after the first frame (job construction dropped from ~4 ms to well under 1 ms once unchanged blocks are reused).


### 3.2 Large-document viewport comparison

The mixed document and table cases improved in every run. The code and prose controls showed no clear change in typical frame time. On Windows (Ryzen 9 7950X), we alternated the release build at `8755955` with the viewport changes five times per case. Values are medians of each run's UI frame p50, with the minimum and maximum in brackets. Frame 0 was the slowest frame in all 60 runs. All times are milliseconds.

| Document / preset | Before p50 [range] | After p50 [range] | Median frame 0, before → after |
| --- | ---: | ---: | ---: |
| 2 MiB mixed / Source | 13.22 [10.08, 14.60] | 1.99 [1.61, 3.14] | 922.74 → 53.62 |
| 2 MiB mixed / Default | 11.66 [11.00, 12.92] | 2.84 [2.81, 3.40] | 57.17 → 53.73 |
| 2,000 table rows / Default | 43.56 [42.07, 45.54] | 0.76 [0.73, 0.98] | 148.31 → 126.67 |
| 2,000 table rows / Reading | 28.65 [27.61, 30.07] | 0.80 [0.78, 0.91] | 70.01 → 63.90 |
| 2,000 code lines / Reading | 5.51 [5.34, 5.64] | 5.58 [5.51, 5.68] | 318.16 → 329.35 |
| `prose_200` / Default | 0.43 [0.40, 0.48] | 0.45 [0.37, 0.47] | 5.37 → 5.17 |

All runs completed 40 edits, added exactly 40 bytes, recorded at least 80 frames and agreed on line and block counts per case. Median process time including startup, pacing and exit fell from 3.61 to 2.43 seconds for mixed Source and from 5.35 to 2.36 seconds for the Default table. This is not keystroke latency. Separate opening screenshots for these six cases and a 1,500-heading outline matched the baseline pixel for pixel in both light and dark themes.

Source now estimates offscreen wraps and measures the visible lines and jump destinations. The outline draws only nearby headings. Tables still measure every cell on a cache miss to preserve column widths and row heights. On a hit, they scan the content to validate the cache but lay out only visible rows and any active editor. In the Visual and Preview regression tests the cached frame lays out fewer than 5% as many cells as the initial frame. The timed edits are in a trailing paragraph, so the table results do not predict the cost of editing a cell or resizing the pane.

### 3.3 Reusing code layouts

Using the viewport build from section 3.2 as the new baseline, five alternating release runs per build on the 2,000-line Rust block in Reading reduced median frame time from **5.43 [5.32, 5.70] to 2.95 [2.88, 3.11] ms**. All ten runs passed the same edit and document checks. Default and Reading screenshots matched pixel for pixel in both themes.

The timed edits follow the code block. An unchanged card now builds zero new styled text jobs on the next frame, but the first frame still highlights and lays out the entire block. Neither first-frame time (327.31 [321.58, 333.63] vs 331.56 [323.57, 338.27] ms) nor total process time (2.68 [2.59, 2.70] vs 2.76 [2.63, 2.94] s) showed a clear improvement. Active search marks bypass layout reuse.

### 3.4 First frame of a large code block

Deferring offscreen syntax highlighting cut the first UI frame by about 83% in both code views. We alternated the release build from section 3.3 with the new build five times per case on the same Windows machine. Values are medians in milliseconds with minimum and maximum in brackets. Frame 0 was the slowest frame in all 30 runs.

| Document / preset | Frame 0 before | Frame 0 after | Frame p50 before | Frame p50 after |
| --- | ---: | ---: | ---: | ---: |
| Rust / Reading | 325.28 [319.17, 345.45] | 54.60 [52.88, 57.12] | 2.98 [2.90, 3.14] | 2.95 [2.93, 4.18] |
| Rust / Default | 326.76 [318.60, 332.29] | 55.01 [53.67, 55.49] | 0.28 [0.25, 0.38] | 0.35 [0.29, 0.39] |
| 2 MiB mixed / Source | 50.80 [50.25, 52.44] | 50.90 [50.26, 52.75] | 1.71 [1.62, 2.03] | 1.70 [1.50, 1.93] |

Frame p50 ranges overlapped in all three cases. On the mixed Source document, frame p90 fell from 3.80 [3.60, 4.12] to 2.60 [2.48, 2.79] ms. This comparison does not isolate which change reduced p90.

The whole Reading process took 2.57 [2.54, 2.77] seconds before and 2.27 [2.22, 2.60] after, including startup, benchmark pacing and exit. Every run passed the edit and document checks in section 3.2. Opening screenshots for these cases, the 1,500-heading outline and the math demo matched byte for byte in both themes.

After fixing caret placement in Visual, we repeated all 30 runs against the same baseline. The first-frame improvement held. Reading fell from 324.75 [317.02, 325.61] to 54.67 [53.80, 57.34] ms and Default from 323.83 [317.42, 329.43] to 55.32 [54.82, 56.26] ms. Reading p50 rose from 2.83 [2.79, 2.90] to 2.98 [2.92, 3.12] ms in the repeat. The two comparisons show no consistent change in Reading p50.

Code cards highlight through the visible rows in batches of 64 lines. The renderer still lays out the entire text to keep wrapping, selection and scroll height stable. The tall-card test compares the clipped and fully highlighted layouts. A first jump deep into the block can still require processing all preceding lines to recover multiline syntax. Search marks can also force full highlighting. The benchmark edits the trailing paragraph, so it does not measure typing inside the block or scrolling through it.

### 3.5 Editing with Preview open

`split_code_edit_reuses_preview_while_parse_is_pending` types inside a 2,000-line Rust block and delays applying the background parse result. Before the fix, Preview rebuilt the unchanged card's styled text on all three subsequent frames. After the fix, it rebuilt it on none of those frames in either theme. This test counts Preview layout jobs, not keystroke latency.

### 3.6 Typing inside a large code block

`bench_active_code_typing` sends one `x` per timed frame to the focused Visual editor in `bench-code.md`. It checks the entire document, focus and collapsed caret after each frame. Each timed edit must also leave the caret visible. The timer covers `egui::Context::run_ui` for Visual alone, including the document update. It excludes validation, opening the file, Preview, GPU rendering and display latency.

```powershell
python scripts/gen_bench_docs.py scripts/bench-data
cargo test --locked --release -p liltmd-app bench_active_code_typing -- --ignored --nocapture
```

Each run prints 40 samples in microseconds per position after 20 warm-up frames. For the baseline, add just the timing test to `48b6be5`. Alternate baseline and candidate five times. Compute the median and nearest-rank p95 per run, then take the median of each across runs. Parentheses show the range of run medians. Both sets ran on Windows with a Ryzen 9 7950X, a 1050 x 700 viewport and the light theme.

| Set and insertion point | Baseline p50 (ms) | Cached p50 (ms) | Baseline p95 (ms) | Cached p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| First, `item_3` | 14.38 (9.50-14.85) | 2.58 (2.49-2.62) | 17.13 | 2.92 |
| First, `item_1995` | 19.07 (17.97-21.33) | 2.97 (2.93-3.05) | 22.89 | 3.19 |
| Repeat, `item_3` | 8.01 (7.75-14.71) | 1.44 (1.43-1.50) | 8.46 | 1.53 |
| Repeat, `item_1995` | 11.70 (11.65-12.72) | 1.71 (1.70-3.05) | 12.63 | 1.82 |

Absolute times varied, but the slowest cached run median beat the fastest baseline median at both positions. The editor reuses eight-line layouts when the text and incoming syntax state match. It still scans the buffer and joins all rows for one `TextEdit`. Adding a newline can shift later batches, and opening a multiline comment can change highlighting through the viewport. These timings cover local identifier edits, not those cases.

## 4. What was done to get there

- **Per-block source highlighting.** The first Source implementation applied syntax styles to a whole-document run list (`set_range` rebuilt the run vector on every style change), which is O(blocks × runs) and made the Source preset take 240–680 ms per frame on the 164 KB document. `build_markdown_job` now computes local run lists per top-level block and appends them in order; source frame time dropped to ~10 ms p50 and the 1.6 MB document became usable at all. The same per-block approach is used by the Visual inline highlight job.
- **Virtualized Visual and Preview.** Both views keep `positions: Vec<(start_byte, top, height)>` from the previous frame, measure heights once per block and cache them by start byte (invalidated when the parsed revision changes), and only render blocks within the viewport ± 700–900 px, estimating the rest with `rich::estimate_block_height`. Synchronized-scroll targets and the top-visible-block anchor are computed from the cached positions rather than from laid-out widgets.
- **Revision-keyed caches.** The source mirror, preview text, visual text, measured heights and inline jobs are keyed by document/parse revision and only updated when it changes; incremental edits are applied through the 512-entry revision log instead of copying the rope. The syntax-highlight cache looks up each code block by content start and checks the exact source and language before reuse. An earlier version cleared it on every keystroke, which forced all 100 code blocks to be re-highlighted on each typed character (p90 26 ms, max 52 ms on the 160 KB document). With the persistent cache and per-block source styling, Source p90 dropped to ~14 ms.
- **Background parsing and recovery.** After initial open, edits above `SYNC_PARSE_LIMIT` (400 KB) queue a copy-on-write rope snapshot. The parse worker skips superseded revisions and converts the snapshot to text. For edits inside a closed top-level fence it can reparse just that block if the boundaries still match. The recovery worker also converts periodic snapshots to text off the UI thread.
- **Minimal edits.** Typing a character produces one `TextEdit` splice from `minimal_diff`; the Rope updates in O(log n). Undo coalescing keeps the history small.
- **Event-driven painting.** Repaints are requested only for background parse completion, automation, toasts and animations; an idle window does not redraw (egui + wgpu present on demand).
- **Native painter renderers.** Each egui context caches up to 64 math layouts and 32 layouts per Mermaid diagram kind. Math sources over 16 KiB and Mermaid sources over 32 KiB bypass these caches. The renderer looks up text galleys at paint time so cached geometry cannot hold stale font atlas references.

## 5. Known limits

- **Parsing:** edits outside the incremental path, including changes across blocks, can still require a full `comrak` parse. On large documents the worker can lag behind typing.
- Source and Split use a single `TextEdit` for small documents. Above 96 KiB or 1,200 lines, Source lays out a window of lines. A single very long line can still cost more than a frame.
- **First paint** can still exceed the frame budget for a large table or a single long code block. The p50 improvements in section 3.2 do not eliminate these stalls.
- **Memory** grows with the egui font atlas, glyph cache and image cache; RSS at 1.6 MB is ~303 MiB, not a function of document size alone.
- **Scope:** historical measurements are single runs. Sections 3.2 through 3.4 compare five runs per build and case. Frame times cover the UI loop on one machine, not GPU presentation or input-to-photon latency.

## 6. Reproducing

```bash
# 1. Build the release binary
cargo build --release -p liltmd-app
# 2. Generate five documents and run the twelve benchmark cases
pwsh scripts/bench.ps1 -SkipBuild -OutDir target/bench-current
# 3. Or run a single configuration by hand
python scripts/gen_bench_docs.py
cargo run --release -p liltmd-app -- --bench --open scripts/bench-data/bench-large.md --preset wysiwyg --bench-out report.json
```

`scripts/gen_bench_docs.py` writes the original `bench-large.md` and `bench-huge.md` plus three stress cases under `scripts/bench-data/`. `bench-mixed.md` has 2 MiB of sections, lists, tables and code. `bench-table.md` has one five-column table with 2,000 body rows. `bench-code.md` has one Rust function with 2,000 assignments. Each stress case ends with a paragraph for the 40 one-byte edits.

Use separate `-OutDir` paths to compare builds on the same machine. The default directory, `scripts/bench-results/`, contains historical reports. The script checks the exit code, frame count, document size, block count and edit samples before replacing each report. Omit `-SkipBuild` to build first.

To check editing inside a code block, run the widget regressions separately. The first checks insertion after Unicode text and a blank line with CRLF endings. The second checks Preview reuse in both themes and types again after the parse catches up. Neither test measures elapsed time.

```bash
cargo test --locked -p liltmd-app code_card_click_inserts_at_clicked_line_after_blank_and_crlf
cargo test --locked -p liltmd-app split_code_edit_reuses_preview_while_parse_is_pending
```
