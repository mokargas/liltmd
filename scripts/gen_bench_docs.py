#!/usr/bin/env python3
"""Generate the deterministic Markdown documents used by the --bench harness.

Usage:
    python scripts/gen_bench_docs.py [out_dir]

Writes bench-large.md (164 KB, 4,205 lines, 1,464 blocks: 500 sections mixing
headings, paragraphs with inline formatting and links, bullet lists, tables,
Rust code blocks and quotes) and bench-huge.md (the same content repeated 10x,
~1.6 MB, 42,041 lines, 14,640 blocks).
"""
import os
import sys


def build_sections() -> str:
    parts = ["---\ntitle: Large Benchmark Document\nauthor: Seemd\n---\n\n# Large document\n\n"]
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


def main() -> int:
    out_dir = sys.argv[1] if len(sys.argv) > 1 else os.path.join("scripts", "bench-data")
    os.makedirs(out_dir, exist_ok=True)
    doc = build_sections()
    large = os.path.join(out_dir, "bench-large.md")
    huge = os.path.join(out_dir, "bench-huge.md")
    with open(large, "w", encoding="utf-8", newline="\n") as f:
        f.write(doc)
    with open(huge, "w", encoding="utf-8", newline="\n") as f:
        f.write(doc * 10)
    print(f"wrote {large} ({os.path.getsize(large)} bytes)")
    print(f"wrote {huge} ({os.path.getsize(huge)} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
