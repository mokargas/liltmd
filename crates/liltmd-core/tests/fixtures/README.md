# Markdown fidelity fixtures

Each `.md` file here is real Markdown exercised by `tests/fidelity.rs`.
`toml_frontmatter.md` is the contrast case for `frontmatter.md`.
`incremental_edits_match_full_parse_across_fixtures` inserts Unicode text, spaces, list markers and CRLF at line starts and EOF of every fixture and checks incremental parsing matches a full parse in both directions.

| Fixture | What it covers / guards |
| --- | --- |
| `gfm_tables.md` | Four GFM tables: all four alignments, escaped pipes, inline code/markup in cells, rows without outer pipes, multiple tables in one file. Guards table parsing, cell splitting and table edits. |
| `task_lists.md` | Checked/unchecked task items, nested tasks, and tasks mixed into bullet and ordered lists. Guards per-item checkbox ranges and `set_task_state`. |
| `nested_lists.md` | Four-level nesting, tight and loose lists, multi-paragraph items, `-`, `*`, `+` bullets, ordered lists with `.` and `)` and non-1 starts, plus a flat list for marker conversion round-trips. Guards list depth, markers and `set_block_prefix`. |
| `blockquotes.md` | Nested quotes three levels deep, lazy continuation, and quotes containing headings, lists, fenced code and paragraphs. Guards quote child block ranges. |
| `code_blocks.md` | Backtick and tilde fences, info strings, an outer fence containing triple backticks, empty and unclosed-at-EOF fences, indented code. Guards code fence/info/content ranges, language/content edits and syntax highlighting. |
| `headings.md` | ATX levels 1-6, optional closing hashes, setext H1/H2, inline formatting/links/emoji in headings, duplicate headings and unique anchors. Guards outline parsing, `set_heading_level` and heading anchors. |
| `inline_formatting.md` | Nested strong/emphasis/strikethrough, backtick code spans, links with titles, images, autolinks, hard/soft breaks, escapes, inline HTML and reference links. Guards inline span ranges and kinds. |
| `footnotes.md` | Multiple footnote definitions, repeated references, a multi-paragraph definition with a list, and an unused definition. Guards `footnote_defs`, footnote block ranges and `FootnoteRef` spans. |
| `math.md` | Inline `$...$` with LaTeX underscores/braces, multi-line `$$` display blocks and an inline `$$...$$` span. Guards `MathBlock`, `InlineMath` and `DisplayMath`. |
| `frontmatter.md` | YAML front matter with quoted values, a list, comments and scalar entries, followed by body blocks. Guards frontmatter detection, entry ranges and body isolation. |
| `toml_frontmatter.md` | A `+++` delimited document used as a contrast case: it must not be treated as YAML front matter by the configured delimiter. |
| `unicode.md` | CJK, ZWJ emoji, decomposed combining accents, RTL Arabic/Hebrew, Cyrillic, Greek, NBSP/thin/em/zero-width spaces. Guards UTF-8 byte offsets, char boundaries and inline span slices. |
| `crlf.md` | Stored with actual CRLF (`\r\n`) line endings throughout, including lists, tables and fenced code. Guards CRLF block/range offsets and preservation of endings across edits. |
| `edge_cases.md` | Blank and whitespace-only lines, trailing spaces, no final newline, thematic breaks, link reference definitions, deeply nested emphasis and a very long line. Guards parser edge cases and offset-0/EOF edits. |
| `large_document.md` | Deterministic 197 KB document with 221 headings, 220 bullet lists, 220 three-column tables and 220 Rust code blocks. Guards outline ordering and table/code-block counts on a realistic large file; timed parse/undo stress uses a generated multi-megabyte document. |
| `empty.md` | Zero-byte file. Guards empty-document parsing, chunk coverage and edits on an empty buffer. |
