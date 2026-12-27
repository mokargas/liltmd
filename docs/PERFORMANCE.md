# Performance

This document reports what was measured on the development machine, how it was measured, what the numbers mean, and where the limits are. Targets: **60+ FPS (frame time under 16 ms)** and **under 16 ms edit-to-preview latency** for typical documents, no UI stalls on large documents, with evidence. Numbers below are from the `--bench` harness driving the real release binary through the real edit → parse → render pipeline.

## 1. Methodology

```bash
cargo build --release -p liltmd-app
target/release/liltmd --bench --open doc.md --preset wysiwyg --bench-out report.json
```

- **Startup** (`startup_ms`): wall time from process start to the first rendered frame being submitted (`Instant` at process start until the first `App::ui` finishes).
- **Frame times** (`frame_ms_*`): wall time spent inside `eframe::App::ui` per frame (not GPU present time or vsync wait), recorded for every frame from startup through the measurement window (85–213 frames), reported as p50/p90/p99/max.
- **Edit-to-preview latency** (`edit_to_parse_ms_*`): for each of 40 single-character edits typed at the end of the document (one per frame), the time from issuing `Document::apply` + `OpenDoc::refresh_parse` until the matching revision is parsed and visible to the views. For documents ≤ 400 KB this is the synchronous parse in the same frame; for larger documents it includes the hand-off to the `liltmd-parse` worker and acceptance of its result. p50 and p95 over 39–40 samples.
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


## 4. What was done to get there

- **Per-block source highlighting.** The first Source implementation applied syntax styles to a whole-document run list (`set_range` rebuilt the run vector on every style change), which is O(blocks × runs) and made the Source preset take 240–680 ms per frame on the 164 KB document. `build_markdown_job` now computes local run lists per top-level block and appends them in order; source frame time dropped to ~10 ms p50 and the 1.6 MB document became usable at all. The same per-block approach is used by the Visual inline highlight job.
- **Virtualized Visual and Preview.** Both views keep `positions: Vec<(start_byte, top, height)>` from the previous frame, measure heights once per block and cache them by start byte (invalidated when the parsed revision changes), and only render blocks within the viewport ± 700–900 px, estimating the rest with `rich::estimate_block_height`. Synchronized-scroll targets and the top-visible-block anchor are computed from the cached positions rather than from laid-out widgets.
- **Revision-keyed caches.** The source mirror, preview text, visual text, measured heights and inline jobs are keyed by document/parse revision and only updated when it changes; incremental edits are applied through the 512-entry revision log instead of copying the rope. The syntax-highlight cache for fenced code blocks is keyed by `(content_start, content_end, hash(language))` and is *not* cleared on edits: an earlier version cleared it on every keystroke, which forced all 100 code blocks to be re-highlighted on each typed character (p90 26 ms, max 52 ms on the 160 KB document). With the persistent cache and per-block source styling, Source p90 dropped to ~14 ms.
- **Background parsing for large files.** Documents over `SYNC_PARSE_LIMIT` (400 KB) are sent to the `liltmd-parse` worker; requests are coalesced per document and superseded revisions are dropped before parsing.
- **Minimal edits.** Typing a character produces one `TextEdit` splice from `minimal_diff`; the Rope updates in O(log n). Undo coalescing keeps the history small.
- **Event-driven painting.** Repaints are requested only for background parse completion, automation, toasts and animations; an idle window does not redraw (egui + wgpu present on demand).
- **Native painter renderers.** Math and Mermaid are laid out and painted directly on the egui painter with cached galleys; no DOM, no web view, no image rasterisation.

## 5. Known limits

- **Edit-to-preview latency on documents well above 400 KB is bound by the full-document `comrak` parse** (~74–81 ms at 1.6 MB), which runs on the worker. The UI never blocks, but the rendered views lag the typed character by that amount on such files until incremental parsing is added. Extending the inline-span layer with incremental per-block reparsing (or diffs of the parsed model) is the natural next optimization.
- **Source and Split presets** use a single `TextEdit` for the whole document: its galley is laid out for all visible text (wrapping included) and rebuilt whenever the text or wrap width changes. On the 160 KB / 4,300-line benchmark this gives p90 14.4 ms (Source) and 19.0 ms (Split) and p99 of 24–29 ms, close to but not always within the 16.7 ms budget. A visible-region-only editor or custom paint-based source view would close the gap.
- **First paint** of a document with many code blocks takes 27–66 ms once (all code blocks are highlighted to build the full source layout; Visual/Preview highlight only the visible ones but pay egui/wgpu warm-up). This is a one-time hitch on opening, not a per-edit cost.
- **Memory** grows with the egui font atlas, glyph cache and image cache; RSS at 1.6 MB is ~303 MiB, not a function of document size alone.
- **Measurements are single-machine, single-run, warm-cache** and measure CPU time inside the UI loop, not GPU present time or input-to-photon latency.

## 6. Reproducing

```bash
# 1. Build the release binary
cargo build --release -p liltmd-app
# 2. Generate the two benchmark documents and run every preset
pwsh scripts/bench.ps1 -SkipBuild        # or omit -SkipBuild to build first
# 3. Or run a single configuration by hand
python scripts/gen_bench_docs.py
cargo run --release -p liltmd-app -- --bench --open scripts/bench-data/bench-large.md --preset wysiwyg --bench-out report.json
```

`scripts/gen_bench_docs.py` deterministically produces `scripts/bench-data/bench-large.md` and `bench-huge.md`; `scripts/bench.ps1` runs all six configurations and writes JSON to `scripts/bench-results/` (the JSON files from the recording run are kept in that folder). To compare a change, run the same script before and after on the same machine; `--bench` always starts from default configuration and never reads user preferences.
