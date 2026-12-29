#!/usr/bin/env python3
"""Generate the deterministic Markdown documents used by the --bench harness.

Usage:
    python scripts/gen_bench_docs.py [out_dir]

Writes bench-large.md (164 KB, 4,205 lines, 1,464 blocks: 500 sections mixing
headings, paragraphs with inline formatting and links, bullet lists, tables,
Rust code blocks and quotes) and bench-huge.md (the same content repeated 10x,
~1.6 MB, 42,041 lines, 14,640 blocks). Also generates the viewport stress
cases: 2 MiB of mixed Markdown, a 2,000-row table, a large Rust block,
a 256 KiB logical line and 399 KB of sections below the old parse cutoff.
"""
import os
import sys


def build_sections() -> str:
    parts = ["---\ntitle: Large Benchmark Document\nauthor: Bench\n---\n\n# Large document\n\n"]
    for i in range(1, 501):
        parts.append(f"## Section {i}\n\n")
        para = (
            "Lorem ipsum dolor sit amet, consectetur adipiscing elit. **Bold text** and "
            "*italic text* with `inline code` and a [link](https://example.com). "
        )
        parts.append(para.ljust(220) + "\n\n")
        if i % 3 == 0:
            parts.append("- First bullet item with some text\n- Second bullet item\n  - Nested item\n- Third item\n\n")
        if i % 4 == 0:
            parts.append(
                "| Column A | Column B | Column C |\n"
                "| :--- | :---: | ---: |\n"
                "| value one | value two | value three |\n"
                "| alpha | beta | gamma |\n\n"
            )
        if i % 5 == 0:
            parts.append(
                "```rust\n"
                f"fn section_{i}(x: u32) -> u32 {{\n"
                "    // a comment\n"
                "    x * 2 + 1\n"
                "}\n"
                "```\n\n"
            )
        if i % 7 == 0:
            parts.append("> A quoted paragraph with a thought worth keeping.\n\n")
    return "".join(parts)


def build_mixed() -> str:
    parts = []
    total = 0
    i = 0
    while total < 2 * 1024 * 1024:
        i += 1
        section = (
            f"## Section {i}\n\n"
            f"Paragraph {i} with **bold**, *italic*, `inline code`, and a [link](https://example.com/{i}). "
            "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.\n\n"
        )
        if i % 5 == 0:
            section += "- item one with **bold**\n- item two with *italic*\n- item three with `code`\n\n"
        if i % 9 == 0:
            section += (
                "| Col A | Col B | Col C |\n| :--- | :---: | ---: |\n"
                f"| row {i} | alpha | 123 |\n| row {i + 1} | beta | 456 |\n\n"
            )
        if i % 11 == 0:
            section += (
                f"```rust\nfn section_{i}(x: usize) -> usize {{\n"
                f"    // highlighted comment\n    x * 2 + {i}\n}}\n```\n\n"
            )
        parts.append(section)
        total += len(section.encode("utf-8"))
    return "".join(parts) + "Final paragraph ending without a newline"


def build_table() -> str:
    rows = [
        "# Quarterly plan\n\nIntro paragraph before a large table.\n\n",
        "| Area | Owner | Status | Progress | Notes |\n",
        "| :--- | :--- | :---: | ---: | :--- |\n",
    ]
    for i in range(2000):
        rows.append(f"| Area {i} | Owner {i} | In progress | {i % 101}% | Note **{i}** with `code` |\n")
    return "".join(rows) + "\nFinal paragraph after the table ending without a newline"


def build_code() -> str:
    body = "".join(
        f"    let item_{i} = value.wrapping_mul({i % 97 + 1}).wrapping_add({i});\n"
        for i in range(2000)
    )
    return (
        "# Large code block\n\nIntro paragraph.\n\n```rust\n"
        "fn compute(value: usize) -> usize {\n"
        f"{body}    value\n}}\n```\n\nFinal paragraph ending without a newline"
    )


def main() -> int:
    out_dir = sys.argv[1] if len(sys.argv) > 1 else os.path.join("scripts", "bench-data")
    os.makedirs(out_dir, exist_ok=True)
    doc = build_sections()
    for name, text in [
        ("large", doc), ("huge", doc * 10), ("mixed", build_mixed()),
        ("table", build_table()), ("code", build_code()),
        ("long-line", "word " * 52428 + "tail"),
        ("medium", (doc * 3)[:398_990] + "\n\nEdit here"),
    ]:
        path = os.path.join(out_dir, f"bench-{name}.md")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        print(f"wrote {path} ({os.path.getsize(path)} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
