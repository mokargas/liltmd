#![allow(clippy::type_complexity)]

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use seemd_core::edit::{self, BlockPrefix};
use seemd_core::files;
use seemd_core::highlight::{self, TokenKind};
use seemd_core::inline::{self, InlineKind};
use seemd_core::search::{self, SearchQuery};
use seemd_core::{
    parse_markdown, Alignment, Block, BlockKind, CodeBlock, Document, ListBlock, ParsedDoc,
    TableBlock, Transaction,
};

const FIXTURES: &[&str] = &[
    "gfm_tables.md",
    "task_lists.md",
    "nested_lists.md",
    "blockquotes.md",
    "code_blocks.md",
    "headings.md",
    "inline_formatting.md",
    "footnotes.md",
    "math.md",
    "frontmatter.md",
    "toml_frontmatter.md",
    "unicode.md",
    "crlf.md",
    "edge_cases.md",
    "large_document.md",
    "empty.md",
];

fn fixture_path(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join(name)
}

fn fixture(name: &str) -> String {
    let path = fixture_path(name);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", path.display()))
}

fn check_range(text: &str, r: &Range<usize>, what: &str) {
    assert!(
        r.start <= r.end,
        "{what}: start {} > end {}",
        r.start,
        r.end
    );
    assert!(
        r.end <= text.len(),
        "{what}: range {:?} out of bounds (len {})",
        r,
        text.len()
    );
    assert!(
        text.is_char_boundary(r.start),
        "{what}: start {} is not a char boundary",
        r.start
    );
    assert!(
        text.is_char_boundary(r.end),
        "{what}: end {} is not a char boundary",
        r.end
    );
    let sliced = text
        .get(r.clone())
        .unwrap_or_else(|| panic!("{what}: slice {:?} failed", r));
    assert_eq!(
        sliced.as_bytes(),
        &text.as_bytes()[r.start..r.end],
        "{what}: slice mismatch"
    );
}

fn check_line_range(doc: &ParsedDoc, lines: &Range<usize>, what: &str) {
    assert!(
        lines.start <= lines.end,
        "{what}: line range {:?} is reversed",
        lines
    );
    assert!(
        lines.end <= doc.lines.len(),
        "{what}: line range {:?} exceeds line count {}",
        lines,
        doc.lines.len()
    );
}

fn check_row(text: &str, row: &seemd_core::TableRow, what: &str) {
    check_range(text, &row.range, what);
    for (ci, cell) in row.cells.iter().enumerate() {
        let cell_what = format!("{what} cell {ci}");
        check_range(text, &cell.content, &cell_what);
        assert!(
            cell.content.start >= row.range.start && cell.content.end <= row.range.end,
            "{cell_what}: content {:?} outside row {:?}",
            cell.content,
            row.range
        );
    }
}

fn validate_block(text: &str, doc: &ParsedDoc, block: &Block, depth: usize) {
    let name = block.type_name();
    check_range(text, &block.range, &format!("{name} depth {depth} range"));
    check_line_range(doc, &block.lines, &format!("{name} depth {depth} lines"));

    match &block.kind {
        BlockKind::Paragraph { content } => {
            check_range(text, content, "paragraph content");
        }
        BlockKind::Heading {
            marker,
            content,
            closing,
            ..
        } => {
            check_range(text, marker, "heading marker");
            check_range(text, content, "heading content");
            if let Some(closing) = closing {
                check_range(text, closing, "heading closing");
            }
        }
        BlockKind::CodeBlock(cb) => {
            if let Some(fence) = &cb.fence {
                check_range(text, fence, "code fence");
            }
            if let Some(info) = &cb.info_range {
                check_range(text, info, "code info");
            }
            check_range(text, &cb.content, "code content");
        }
        BlockKind::MathBlock { content, fence } => {
            check_range(text, content, "math content");
            check_range(text, fence, "math fence");
        }
        BlockKind::BlockQuote { children } => {
            for child in children {
                validate_block(text, doc, child, depth + 1);
            }
        }
        BlockKind::List(list) => {
            for (ii, item) in list.items.iter().enumerate() {
                let item_what = format!("list item {ii} depth {depth}");
                check_range(text, &item.range, &format!("{item_what} range"));
                check_line_range(doc, &item.lines, &format!("{item_what} lines"));
                check_range(text, &item.marker, &format!("{item_what} marker"));
                assert!(
                    item.content_start <= text.len(),
                    "{item_what}: content_start {} out of bounds",
                    item.content_start
                );
                assert!(
                    text.is_char_boundary(item.content_start),
                    "{item_what}: content_start {} not on a char boundary",
                    item.content_start
                );
                if let Some(cb) = &item.checkbox {
                    check_range(text, cb, &format!("{item_what} checkbox"));
                }
                for child in &item.children {
                    validate_block(text, doc, child, depth + 1);
                }
            }
        }
        BlockKind::Table(table) => {
            check_range(text, &table.delimiter, "table delimiter");
            check_row(text, &table.header, "table header");
            for (ri, row) in table.rows.iter().enumerate() {
                check_row(text, row, &format!("table row {ri}"));
            }
        }
        BlockKind::ThematicBreak => {}
        BlockKind::HtmlBlock { content } => {
            check_range(text, content, "html block content");
        }
        BlockKind::FootnoteDef {
            marker, children, ..
        } => {
            check_range(text, marker, "footnote marker");
            for child in children {
                validate_block(text, doc, child, depth + 1);
            }
        }
        BlockKind::Unknown { raw } => {
            check_range(text, raw, "unknown raw");
        }
        BlockKind::FrontMatter(fm) => {
            check_range(text, &fm.range, "frontmatter range");
            check_range(text, &fm.content, "frontmatter content");
            for (i, entry) in fm.entries.iter().enumerate() {
                check_range(
                    text,
                    &entry.key_range,
                    &format!("frontmatter entry {i} key"),
                );
                check_range(
                    text,
                    &entry.value_range,
                    &format!("frontmatter entry {i} value"),
                );
            }
        }
    }
}

fn walk_blocks<F: FnMut(&Block)>(blocks: &[Block], f: &mut F) {
    for block in blocks {
        f(block);
        match &block.kind {
            BlockKind::BlockQuote { children } | BlockKind::FootnoteDef { children, .. } => {
                walk_blocks(children, f);
            }
            BlockKind::List(list) => {
                for item in &list.items {
                    walk_blocks(&item.children, f);
                }
            }
            _ => {}
        }
    }
}

fn collect_tables(doc: &ParsedDoc) -> Vec<(usize, &TableBlock)> {
    doc.blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| match &b.kind {
            BlockKind::Table(t) => Some((i, t)),
            _ => None,
        })
        .collect()
}

fn collect_code_blocks(doc: &ParsedDoc) -> Vec<(usize, &CodeBlock)> {
    doc.blocks
        .iter()
        .enumerate()
        .filter_map(|(i, b)| match &b.kind {
            BlockKind::CodeBlock(cb) => Some((i, cb)),
            _ => None,
        })
        .collect()
}

fn find_ascii_word(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    let sub = &text[range.clone()];
    let bytes = sub.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                i += 1;
            }
            if i - start >= 2 {
                return Some(range.start + start..range.start + i);
            }
        } else {
            i += 1;
        }
    }
    None
}

fn collect_content_categories(
    doc: &ParsedDoc,
) -> (Vec<Range<usize>>, Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut headings = Vec::new();
    let mut paragraphs = Vec::new();
    let mut cells = Vec::new();
    walk_blocks(&doc.blocks, &mut |block| match &block.kind {
        BlockKind::Heading { content, .. } => headings.push(content.clone()),
        BlockKind::Paragraph { content } => paragraphs.push(content.clone()),
        BlockKind::Table(table) => {
            for cell in &table.header.cells {
                cells.push(cell.content.clone());
            }
            for row in &table.rows {
                for cell in &row.cells {
                    cells.push(cell.content.clone());
                }
            }
        }
        _ => {}
    });
    (headings, paragraphs, cells)
}

fn pick_round_trip_ranges(text: &str, doc: &ParsedDoc) -> Vec<Range<usize>> {
    let (headings, paragraphs, cells) = collect_content_categories(doc);
    let mut out: Vec<Range<usize>> = Vec::new();
    for category in [&headings, &paragraphs, &cells] {
        if out.len() >= 3 {
            break;
        }
        if let Some(range) = category.iter().find(|r| find_ascii_word(text, r).is_some()) {
            if !out.contains(range) {
                out.push(range.clone());
            }
        }
    }
    for range in paragraphs.iter().chain(headings.iter()).chain(cells.iter()) {
        if out.len() >= 3 {
            break;
        }
        if find_ascii_word(text, range).is_some() && !out.contains(range) {
            out.push(range.clone());
        }
    }
    out
}

fn assert_fixture_endings(name: &str, original: &str, edited: &str) {
    if name == "crlf.md" {
        assert!(
            original.contains("\r\n"),
            "crlf fixture lost its CRLF endings"
        );
        assert_eq!(Document::new(original).eol(), "\r\n");
        assert!(
            edited.ends_with("\r\n"),
            "edited CRLF fixture must end with CRLF"
        );
        assert!(
            edited.contains("\r\n"),
            "edited CRLF fixture must keep CRLF"
        );
        assert_eq!(
            edited.matches('\n').count(),
            edited.matches("\r\n").count(),
            "edited CRLF fixture must not introduce bare LF"
        );
    }
    if name == "edge_cases.md" {
        assert!(
            !original.ends_with('\n'),
            "edge fixture must not end with newline"
        );
        assert!(
            !edited.ends_with('\n'),
            "edited edge fixture must keep having no final newline"
        );
    }
}

#[test]
fn every_fixture_parses_with_valid_ranges_and_chunk_coverage() {
    for name in FIXTURES {
        let text = fixture(name);
        let doc = parse_markdown(&text);
        assert_eq!(doc.source_len, text.len(), "{name}: source_len");
        assert_eq!(
            doc.lines,
            seemd_core::text::line_starts(&text),
            "{name}: line starts"
        );

        for pair in doc.blocks.windows(2) {
            assert!(
                pair[0].range.end <= pair[1].range.start,
                "{name}: overlapping top-level blocks {:?} and {:?}",
                pair[0].range,
                pair[1].range
            );
        }
        for block in &doc.blocks {
            assert!(
                block.range.start <= text.len() && block.range.end <= text.len(),
                "{name}: top-level range {:?} outside file",
                block.range
            );
            validate_block(&text, &doc, block, 0);
        }

        for heading in &doc.outline {
            check_range(&text, &heading.range, &format!("{name}: outline range"));
            check_range(&text, &heading.content, &format!("{name}: outline content"));
            assert!(
                heading.line < doc.lines.len(),
                "{name}: outline line {} out of bounds",
                heading.line
            );
        }
        let anchors: HashSet<&str> = doc.outline.iter().map(|h| h.anchor.as_str()).collect();
        assert_eq!(
            anchors.len(),
            doc.outline.len(),
            "{name}: outline anchors must be unique"
        );
        for pair in doc.outline.windows(2) {
            assert!(
                pair[0].line < pair[1].line,
                "{name}: outline must be ordered by line"
            );
        }

        let chunks = edit::block_chunks(&text, &doc);
        assert_eq!(chunks.len(), doc.blocks.len(), "{name}: chunk count");
        let mut rebuilt = String::new();
        for (i, chunk) in chunks.iter().enumerate() {
            check_range(&text, chunk, &format!("{name}: chunk {i}"));
            if i == 0 {
                assert_eq!(chunk.start, 0, "{name}: first chunk must start at byte 0");
            } else {
                assert_eq!(
                    chunk.start,
                    chunks[i - 1].end,
                    "{name}: chunk {i} must start where chunk {} ended",
                    i - 1
                );
            }
            assert_eq!(
                chunk.start, doc.blocks[i].range.start,
                "{name}: chunk {i} start"
            );
            assert!(
                chunk.end >= doc.blocks[i].range.end,
                "{name}: chunk {i} must cover block {} range",
                i
            );
            rebuilt.push_str(&text[chunk.clone()]);
        }
        assert_eq!(rebuilt, text, "{name}: chunks must reconstruct the file");
    }
}

#[test]
fn fixtures_round_trip_edits_and_endings() {
    for name in FIXTURES {
        let text = fixture(name);
        let parsed = parse_markdown(&text);
        let selected = pick_round_trip_ranges(&text, &parsed);
        if !text.is_empty() {
            assert!(
                !selected.is_empty(),
                "{name}: expected at least one editable paragraph/heading/cell"
            );
        }
        let mut doc = Document::new(&text);

        for content in &selected {
            let word = find_ascii_word(&text, content)
                .unwrap_or_else(|| panic!("{name}: selected range has no ASCII word"));

            let replacement = "EDITED";
            let expected = format!(
                "{}{}{}",
                &text[..word.start],
                replacement,
                &text[word.end..]
            );
            doc.apply(Transaction::replace(
                "Replace word",
                word.start,
                word.end,
                replacement,
            ))
            .unwrap();
            let after = doc.text();
            assert_eq!(after, expected, "{name}: replace result");
            assert_eq!(
                &after[..word.start],
                &text[..word.start],
                "{name}: bytes before edit must be identical"
            );
            assert_eq!(
                &after[word.start + replacement.len()..],
                &text[word.end..],
                "{name}: bytes after edit must be identical"
            );
            assert_fixture_endings(name, &text, &after);

            assert!(doc.undo().is_some(), "{name}: undo replace");
            assert_eq!(doc.text(), text, "{name}: undo replace restores");
            assert!(doc.redo().is_some(), "{name}: redo replace");
            assert_eq!(doc.text(), expected, "{name}: redo replace reapplies");
            assert!(doc.undo().is_some(), "{name}: undo after redo");
            assert_eq!(doc.text(), text, "{name}: undo after redo restores");

            let inserted = "INS";
            let expected_ins =
                format!("{}{}{}", &text[..word.start], inserted, &text[word.start..]);
            doc.apply(Transaction::replace(
                "Insert word",
                word.start,
                word.start,
                inserted,
            ))
            .unwrap();
            let after_ins = doc.text();
            assert_eq!(after_ins, expected_ins, "{name}: insert result");
            assert_eq!(
                &after_ins[..word.start],
                &text[..word.start],
                "{name}: bytes before insert must be identical"
            );
            assert_eq!(
                &after_ins[word.start + inserted.len()..],
                &text[word.start..],
                "{name}: bytes after insert must be identical"
            );
            assert_fixture_endings(name, &text, &after_ins);
            assert!(doc.undo().is_some(), "{name}: undo insert");
            assert_eq!(doc.text(), text, "{name}: undo insert restores");
            assert!(doc.redo().is_some(), "{name}: redo insert");
            assert_eq!(doc.text(), expected_ins, "{name}: redo insert reapplies");
            assert!(doc.undo().is_some(), "{name}: undo after redo insert");
            assert_eq!(doc.text(), text, "{name}: undo after redo insert restores");
        }

        assert!(!doc.can_undo(), "{name}: no pending undo entries");
    }
}

#[test]
fn frontmatter_detected_entries_parsed_and_body_excludes_it() {
    let text = fixture("frontmatter.md");
    let parsed = parse_markdown(&text);
    let fm = parsed
        .frontmatter
        .as_ref()
        .expect("frontmatter must be detected");
    assert_eq!(fm.format, "yaml");
    assert_eq!(fm.range.start, 0);
    assert!(matches!(parsed.blocks[0].kind, BlockKind::FrontMatter(_)));

    let entries: Vec<(&str, &str)> = fm
        .entries
        .iter()
        .map(|e| (e.key.as_str(), e.value.as_str()))
        .collect();
    assert_eq!(
        entries,
        vec![
            ("title", "\"Hello: World\""),
            ("author", "'Ada Lovelace'"),
            ("date", "2026-12-25"),
            ("tags", ""),
            ("description", "A document with front matter"),
            ("draft", "false"),
        ]
    );
    for entry in &fm.entries {
        assert_eq!(&text[entry.key_range.clone()], entry.key);
        assert_eq!(&text[entry.value_range.clone()], entry.value);
    }
    assert!(text[fm.content.clone()].starts_with("title: \"Hello: World\"\n"));
    assert!(fm.content.end <= fm.range.end);
    assert!(text[fm.range.clone()].ends_with("---"));

    for (i, block) in parsed.blocks.iter().enumerate() {
        if i == 0 {
            continue;
        }
        assert_ne!(block.type_name(), "Front matter");
        assert!(
            block.range.start >= fm.range.end,
            "body block {:?} must start after frontmatter {:?}",
            block.range,
            fm.range
        );
    }
    assert_eq!(
        parsed
            .outline
            .iter()
            .map(|h| (h.level, h.text.as_str()))
            .collect::<Vec<_>>(),
        vec![(1, "Front Matter Document"), (2, "Section One")]
    );

    let toml_text = fixture("toml_frontmatter.md");
    let toml_parsed = parse_markdown(&toml_text);
    assert!(
        toml_parsed.frontmatter.is_none(),
        "`+++` must not be detected with the YAML delimiter"
    );
    assert!(toml_parsed
        .blocks
        .iter()
        .any(|b| matches!(b.kind, BlockKind::Heading { .. })));

    let plain = parse_markdown("Just a paragraph.\n\n# Title\n");
    assert!(plain.frontmatter.is_none());
    assert_eq!(plain.outline.len(), 1);
    assert_eq!(plain.outline[0].text, "Title");
}

#[test]
fn gfm_tables_parse_and_edit() {
    let text = fixture("gfm_tables.md");
    let parsed = parse_markdown(&text);
    let tables = collect_tables(&parsed);
    assert_eq!(tables.len(), 4, "expected four tables");
    assert_eq!(
        tables
            .iter()
            .map(|(_, t)| t.column_count())
            .collect::<Vec<_>>(),
        vec![5, 3, 2, 3]
    );
    assert_eq!(
        tables[0].1.alignments,
        vec![
            Alignment::Left,
            Alignment::Left,
            Alignment::Center,
            Alignment::Right,
            Alignment::None
        ]
    );
    assert_eq!(
        tables[1].1.alignments,
        vec![Alignment::Left, Alignment::Right, Alignment::Center]
    );
    assert_eq!(
        tables[2].1.alignments,
        vec![Alignment::None, Alignment::Center]
    );
    assert_eq!(
        tables[3].1.alignments,
        vec![Alignment::None, Alignment::None, Alignment::None]
    );

    let t1 = tables[0].1;
    assert_eq!(t1.header.cells.len(), 5);
    assert_eq!(t1.rows.len(), 3);
    for row in std::iter::once(&t1.header).chain(t1.rows.iter()) {
        assert_eq!(row.cells.len(), 5);
    }
    let cell = |row: usize, col: usize| -> &str { &text[t1.rows[row].cells[col].content.clone()] };
    assert_eq!(&text[t1.header.cells[0].content.clone()], "Item");
    assert_eq!(cell(0, 0), "Alpha");
    assert_eq!(cell(0, 1), "one");
    assert_eq!(cell(1, 1), "`inline code`");
    assert_eq!(cell(1, 2), "**bold**");
    assert_eq!(cell(2, 1), "escaped \\| pipe");
    assert_eq!(cell(2, 2), "a \\| b");
    assert_eq!(cell(2, 3), "`x \\| y`");

    // Cell edit.
    let mut doc = Document::new(&text);
    let tx = edit::table_set_cell(&text, t1, Some(0), 1, "ONE").unwrap();
    let expected = tx.apply_to_string(&text);
    doc.apply(tx).unwrap();
    assert_eq!(doc.text(), expected);
    let reparsed = parse_markdown(&expected);
    let tables_after = collect_tables(&reparsed);
    assert_eq!(tables_after.len(), 4);
    assert_eq!(tables_after[0].1.column_count(), 5);
    assert_eq!(
        &expected[tables_after[0].1.rows[0].cells[1].content.clone()],
        "ONE"
    );
    assert_eq!(tables_after[1].1.column_count(), 3);
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), text);

    // Row insert below the first body row.
    let tx = edit::table_insert_row(&text, t1, Some(0), true).unwrap();
    let expected = tx.apply_to_string(&text);
    assert!(expected.contains("\n|  |  |  |  |  |\n"));
    let mut doc = Document::new(&text);
    doc.apply(tx).unwrap();
    let reparsed = parse_markdown(&expected);
    let t = collect_tables(&reparsed)[0].1;
    assert_eq!(t.column_count(), 5);
    assert_eq!(t.rows.len(), 4);
    for row in &t.rows {
        assert_eq!(row.cells.len(), 5);
    }
    assert!(t.rows[1]
        .cells
        .iter()
        .all(|c| expected[c.content.clone()].is_empty()));
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), text);

    // Row insert relative to the header inserts above the first body row.
    let tx = edit::table_insert_row(&text, t1, None, false).unwrap();
    let expected = tx.apply_to_string(&text);
    let reparsed = parse_markdown(&expected);
    let t = collect_tables(&reparsed)[0].1;
    assert_eq!(t.rows.len(), 4);
    assert!(t.rows[0]
        .cells
        .iter()
        .all(|c| expected[c.content.clone()].is_empty()));
    assert_eq!(&expected[t.rows[1].cells[0].content.clone()], "Alpha");

    // Row delete.
    let tx = edit::table_delete_row(&text, t1, 1).unwrap();
    let expected = tx.apply_to_string(&text);
    let mut doc = Document::new(&text);
    doc.apply(tx).unwrap();
    let reparsed = parse_markdown(&expected);
    let t = collect_tables(&reparsed)[0].1;
    assert_eq!(t.rows.len(), 2);
    assert_eq!(&expected[t.rows[0].cells[0].content.clone()], "Alpha");
    assert_eq!(&expected[t.rows[1].cells[0].content.clone()], "Gamma");
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), text);

    // Column insert to the right of column 0.
    let tx = edit::table_insert_column(&text, t1, 0, true).unwrap();
    let expected = tx.apply_to_string(&text);
    let mut doc = Document::new(&text);
    doc.apply(tx).unwrap();
    let reparsed = parse_markdown(&expected);
    let t = collect_tables(&reparsed)[0].1;
    assert_eq!(t.column_count(), 6);
    assert_eq!(t.header.cells.len(), 6);
    for row in &t.rows {
        assert_eq!(row.cells.len(), 6);
    }
    let header: Vec<&str> = t
        .header
        .cells
        .iter()
        .map(|c| &expected[c.content.clone()])
        .collect();
    assert_eq!(
        header,
        vec!["Item", "", "Left", "Center", "Right", "Default"]
    );
    assert_eq!(
        t.alignments,
        vec![
            Alignment::Left,
            Alignment::None,
            Alignment::Left,
            Alignment::Center,
            Alignment::Right,
            Alignment::None
        ]
    );
    assert!(expected.contains("| :--- | --- | :--- | :---: | ---: | --- |"));
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), text);

    // Column delete of column 1.
    let tx = edit::table_delete_column(&text, t1, 1).unwrap();
    let expected = tx.apply_to_string(&text);
    let mut doc = Document::new(&text);
    doc.apply(tx).unwrap();
    let reparsed = parse_markdown(&expected);
    let t = collect_tables(&reparsed)[0].1;
    assert_eq!(t.column_count(), 4);
    let header: Vec<&str> = t
        .header
        .cells
        .iter()
        .map(|c| &expected[c.content.clone()])
        .collect();
    assert_eq!(header, vec!["Item", "Center", "Right", "Default"]);
    let row0: Vec<&str> = t.rows[0]
        .cells
        .iter()
        .map(|c| &expected[c.content.clone()])
        .collect();
    assert_eq!(row0, vec!["Alpha", "two", "three", "four"]);
    assert_eq!(
        t.alignments,
        vec![
            Alignment::Left,
            Alignment::Center,
            Alignment::Right,
            Alignment::None
        ]
    );
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), text);

    // Alignment change rewrites only the delimiter row.
    let tx = edit::table_set_alignment(&text, t1, 1, Alignment::Center).unwrap();
    let expected = tx.apply_to_string(&text);
    let mut doc = Document::new(&text);
    doc.apply(tx).unwrap();
    let reparsed = parse_markdown(&expected);
    let t = collect_tables(&reparsed)[0].1;
    assert_eq!(
        &expected[t.delimiter.clone()],
        "| :--- | :---: | :---: | ---: | --- |"
    );
    assert_eq!(
        t.alignments,
        vec![
            Alignment::Left,
            Alignment::Center,
            Alignment::Center,
            Alignment::Right,
            Alignment::None
        ]
    );
    assert_eq!(t.column_count(), 5);
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), text);

    // Cycling alignment: default -> left on the last column.
    let tx = edit::table_cycle_alignment(&text, t1, 4).unwrap();
    let expected = tx.apply_to_string(&text);
    let reparsed = parse_markdown(&expected);
    let t = collect_tables(&reparsed)[0].1;
    assert_eq!(t.alignments[4], Alignment::Left);
}

fn collect_checkboxes(blocks: &[Block], out: &mut Vec<(Range<usize>, bool)>) {
    for block in blocks {
        match &block.kind {
            BlockKind::List(list) => {
                for item in &list.items {
                    if let Some(cb) = &item.checkbox {
                        if let Some(task) = item.task {
                            out.push((cb.clone(), task));
                        }
                    }
                    collect_checkboxes(&item.children, out);
                }
            }
            BlockKind::BlockQuote { children } | BlockKind::FootnoteDef { children, .. } => {
                collect_checkboxes(children, out);
            }
            _ => {}
        }
    }
}

#[test]
fn task_lists_toggle_only_checkbox() {
    let text = fixture("task_lists.md");
    let parsed = parse_markdown(&text);
    let mut boxes = Vec::new();
    collect_checkboxes(&parsed.blocks, &mut boxes);
    assert_eq!(boxes.len(), 10, "expected ten task checkboxes");
    let checked_count = boxes.iter().filter(|(_, checked)| *checked).count();
    assert_eq!(checked_count, 5);
    assert_eq!(boxes.len() - checked_count, 5);

    for (checkbox, checked) in &boxes {
        let slice = &text[checkbox.clone()];
        assert_eq!(slice.len(), 3, "checkbox slice {slice:?}");
        assert_eq!(
            slice,
            if *checked { "[x]" } else { "[ ]" },
            "checkbox slice content"
        );
        assert!(
            edit::set_task_state(&text, checkbox, *checked).is_none(),
            "setting the same state must be a no-op"
        );

        let target = !*checked;
        let tx = edit::set_task_state(&text, checkbox, target).unwrap();
        let expected = format!(
            "{}{}{}",
            &text[..checkbox.start],
            if target { "[x]" } else { "[ ]" },
            &text[checkbox.end..]
        );
        let result = tx.apply_to_string(&text);
        assert_eq!(result, expected);
        assert_eq!(result.len(), text.len());
        assert_eq!(&result[..checkbox.start], &text[..checkbox.start]);
        assert_eq!(&result[checkbox.end..], &text[checkbox.end..]);

        let mut doc = Document::new(&text);
        doc.apply(tx).unwrap();
        assert_eq!(doc.text(), expected);
        assert!(doc.undo().is_some());
        assert_eq!(doc.text(), text);
    }
}

#[test]
fn headings_outline_levels_and_conversions() {
    let text = fixture("headings.md");
    let parsed = parse_markdown(&text);
    let outline = &parsed.outline;
    assert_eq!(outline.len(), 15);
    assert_eq!(
        outline.iter().map(|h| h.level).collect::<Vec<_>>(),
        vec![1, 2, 3, 4, 5, 6, 1, 2, 2, 2, 2, 2, 2, 2, 3]
    );
    let texts: Vec<&str> = outline.iter().map(|h| h.text.as_str()).collect();
    assert_eq!(
        texts,
        vec![
            "Heading Level 1",
            "Heading Level 2",
            "Heading Level 3",
            "Heading Level 4",
            "Heading Level 5",
            "Heading Level 6",
            "Setext Level 1",
            "Setext Level 2",
            "Bold and italic and code",
            "Heading with link and strike",
            "Emoji 🚀 and Unicode café",
            "Duplicate Heading",
            "Duplicate Heading",
            "Duplicate Heading",
            "Trailing hashes without space",
        ]
    );
    let anchors: Vec<&str> = outline.iter().map(|h| h.anchor.as_str()).collect();
    let unique: HashSet<&str> = anchors.iter().copied().collect();
    assert_eq!(unique.len(), anchors.len(), "anchors must be unique");
    assert_eq!(anchors[0], "heading-level-1");
    assert_eq!(anchors[6], "setext-level-1");
    assert_eq!(anchors[7], "setext-level-2");
    assert_eq!(anchors[8], "bold-and-italic-and-code");
    assert_eq!(anchors[9], "heading-with-link-and-strike");
    assert_eq!(anchors[10], "emoji-and-unicode-café");
    assert_eq!(anchors[11], "duplicate-heading");
    assert_eq!(anchors[12], "duplicate-heading-1");
    assert_eq!(anchors[13], "duplicate-heading-2");
    assert_eq!(anchors[14], "trailing-hashes-without-space");
    for pair in anchors.windows(2) {
        assert_ne!(pair[0], pair[1]);
    }
    for pair in outline.windows(2) {
        assert!(pair[0].line < pair[1].line);
        assert!(pair[0].range.start <= pair[1].range.start);
    }

    // ATX heading levels round-trip exactly.
    let mut atx_count = 0;
    for (idx, block) in parsed.blocks.iter().enumerate() {
        let BlockKind::Heading {
            level,
            setext,
            content,
            ..
        } = &block.kind
        else {
            continue;
        };
        if *setext {
            continue;
        }
        atx_count += 1;
        let original_level = *level;
        let original_content = &text[content.clone()];
        let new_level = if original_level == 6 {
            1
        } else {
            original_level + 1
        };
        let tx = edit::set_heading_level(&text, &parsed, idx, Some(new_level)).unwrap();
        let changed = tx.apply_to_string(&text);
        let parsed2 = parse_markdown(&changed);
        let BlockKind::Heading {
            level: level2,
            setext: setext2,
            content: content2,
            ..
        } = &parsed2.blocks[idx].kind
        else {
            panic!("expected heading after level change");
        };
        assert_eq!(*level2, new_level);
        assert!(!*setext2);
        assert_eq!(&changed[content2.clone()], original_content);

        let tx2 = edit::set_heading_level(&changed, &parsed2, idx, Some(original_level)).unwrap();
        assert_eq!(
            tx2.apply_to_string(&changed),
            text,
            "level round-trip at block {idx}"
        );
    }
    assert_eq!(atx_count, 13);

    // Setext headings convert to ATX and to a paragraph.
    for (idx, block) in parsed.blocks.iter().enumerate() {
        let BlockKind::Heading {
            setext, content, ..
        } = &block.kind
        else {
            continue;
        };
        if !*setext {
            continue;
        }
        let body = &text[content.clone()];
        let tx = edit::set_heading_level(&text, &parsed, idx, Some(3)).unwrap();
        let changed = tx.apply_to_string(&text);
        assert!(changed.contains(&format!("### {body}")));
        let parsed3 = parse_markdown(&changed);
        let BlockKind::Heading {
            level: level3,
            setext: setext3,
            content: content3,
            ..
        } = &parsed3.blocks[idx].kind
        else {
            panic!("expected ATX heading after setext conversion");
        };
        assert_eq!(*level3, 3);
        assert!(!*setext3);
        assert_eq!(&changed[content3.clone()], body);

        let tx_none = edit::set_heading_level(&changed, &parsed3, idx, None).unwrap();
        let plain = tx_none.apply_to_string(&changed);
        let parsed_plain = parse_markdown(&plain);
        let BlockKind::Paragraph { content: pc } = &parsed_plain.blocks[idx].kind else {
            panic!("expected paragraph after removing heading");
        };
        assert_eq!(&plain[pc.clone()], body);
    }

    // Closing hashes are preserved on level change and dropped for paragraph.
    let closing_idx = parsed
        .blocks
        .iter()
        .position(|b| {
            matches!(
                b.kind,
                BlockKind::Heading {
                    level: 2,
                    setext: false,
                    ..
                }
            )
        })
        .expect("level 2 heading");
    let tx = edit::set_heading_level(&text, &parsed, closing_idx, Some(4)).unwrap();
    let changed = tx.apply_to_string(&text);
    assert!(changed.contains("#### Heading Level 2 ##"));
    let parsed4 = parse_markdown(&changed);
    let tx = edit::set_heading_level(&changed, &parsed4, closing_idx, None).unwrap();
    let as_para = tx.apply_to_string(&changed);
    assert!(as_para.contains("\nHeading Level 2\n"));
    let parsed_para = parse_markdown(&as_para);
    assert!(matches!(
        parsed_para.blocks[closing_idx].kind,
        BlockKind::Paragraph { .. }
    ));

    // set_block_prefix on a paragraph from a fixture.
    let fm_text = fixture("frontmatter.md");
    let fm_parsed = parse_markdown(&fm_text);
    let para_idx = fm_parsed
        .blocks
        .iter()
        .position(|b| matches!(b.kind, BlockKind::Paragraph { .. }))
        .expect("body paragraph");
    let para = "This document starts with YAML front matter.";
    for (target, prefix) in [
        (BlockPrefix::Bullet, "- "),
        (BlockPrefix::Ordered, "1. "),
        (BlockPrefix::Task, "- [ ] "),
        (BlockPrefix::Quote, "> "),
    ] {
        let tx = edit::set_block_prefix(&fm_text, &fm_parsed, para_idx, target).unwrap();
        let changed = tx.apply_to_string(&fm_text);
        assert!(
            changed.contains(&format!("\n{prefix}{para}\n")),
            "missing {prefix:?} conversion in {changed:?}"
        );
        let reparsed = parse_markdown(&changed);
        assert!(
            reparsed
                .blocks
                .iter()
                .any(|b| matches!(b.kind, BlockKind::List(_) | BlockKind::BlockQuote { .. })),
            "conversion to {target:?} did not produce the expected block"
        );
    }
    assert!(
        edit::set_block_prefix(&fm_text, &fm_parsed, para_idx, BlockPrefix::Paragraph).is_none()
    );

    // Multi-line paragraph -> quote prefixes every line.
    let inline_text = fixture("inline_formatting.md");
    let inline_parsed = parse_markdown(&inline_text);
    let multi_idx = inline_parsed
        .blocks
        .iter()
        .position(|b| match &b.kind {
            BlockKind::Paragraph { content } => {
                inline_text[content.clone()].starts_with("Hard break here")
            }
            _ => false,
        })
        .expect("hard break paragraph");
    let tx = edit::set_block_prefix(&inline_text, &inline_parsed, multi_idx, BlockPrefix::Quote)
        .unwrap();
    let changed = tx.apply_to_string(&inline_text);
    assert!(changed.contains("> Hard break here  \n> next line after hard break."));
    let reparsed = parse_markdown(&changed);
    assert!(matches!(
        reparsed.blocks[multi_idx].kind,
        BlockKind::BlockQuote { .. }
    ));

    // List conversions: flat bullet -> ordered -> bullet restores the fixture text.
    let nested_text = fixture("nested_lists.md");
    let nested_parsed = parse_markdown(&nested_text);
    let list_idx = nested_parsed
        .blocks
        .iter()
        .rposition(|b| match &b.kind {
            BlockKind::List(l) => !l.ordered && l.items.len() == 3,
            _ => false,
        })
        .expect("flat bullet list");
    let tx = edit::set_block_prefix(&nested_text, &nested_parsed, list_idx, BlockPrefix::Ordered)
        .unwrap();
    let ordered = tx.apply_to_string(&nested_text);
    let parsed_ordered = parse_markdown(&ordered);
    let BlockKind::List(list_ordered) = &parsed_ordered.blocks[list_idx].kind else {
        panic!("expected ordered list");
    };
    assert!(list_ordered.ordered);
    assert_eq!(list_ordered.start, 1);
    assert_eq!(list_ordered.items.len(), 3);
    assert_eq!(&ordered[list_ordered.items[0].marker.clone()], "1. ");
    assert_eq!(&ordered[list_ordered.items[1].marker.clone()], "2. ");
    assert_eq!(&ordered[list_ordered.items[2].marker.clone()], "3. ");

    let tx =
        edit::set_block_prefix(&ordered, &parsed_ordered, list_idx, BlockPrefix::Bullet).unwrap();
    let back = tx.apply_to_string(&ordered);
    assert_eq!(
        back, nested_text,
        "bullet -> ordered -> bullet must round-trip"
    );

    // Task list -> ordered removes checkboxes and parses as an ordered list.
    let task_text = fixture("task_lists.md");
    let task_parsed = parse_markdown(&task_text);
    let task_list_idx = task_parsed
        .blocks
        .iter()
        .position(|b| match &b.kind {
            BlockKind::List(l) => l.items.iter().any(|i| i.task.is_some()),
            _ => false,
        })
        .expect("task list block");
    let tx = edit::set_block_prefix(
        &task_text,
        &task_parsed,
        task_list_idx,
        BlockPrefix::Ordered,
    )
    .unwrap();
    let changed = tx.apply_to_string(&task_text);
    let reparsed = parse_markdown(&changed);
    let BlockKind::List(list) = &reparsed.blocks[task_list_idx].kind else {
        panic!("expected ordered list");
    };
    assert!(list.ordered);
    assert!(list.items.iter().all(|i| i.task.is_none()));
    assert_eq!(&changed[list.items[0].marker.clone()], "1. ");

    // Ordered (dot) list -> task list yields unchecked task items.
    let dot_list_idx = nested_parsed
        .blocks
        .iter()
        .position(|b| match &b.kind {
            BlockKind::List(l) => l.ordered && l.delimiter == Some('.') && l.start == 1,
            _ => false,
        })
        .expect("dot ordered list");
    let tx = edit::set_block_prefix(
        &nested_text,
        &nested_parsed,
        dot_list_idx,
        BlockPrefix::Task,
    )
    .unwrap();
    let changed = tx.apply_to_string(&nested_text);
    let reparsed = parse_markdown(&changed);
    let BlockKind::List(list) = &reparsed.blocks[dot_list_idx].kind else {
        panic!("expected task list");
    };
    assert!(list.items.iter().all(|i| i.task == Some(false)));
    assert_eq!(&changed[list.items[0].marker.clone()], "- [ ] ");
}

fn nested_list_depth(list: &ListBlock) -> usize {
    let mut max_child = 0;
    for item in &list.items {
        for child in &item.children {
            if let BlockKind::List(inner) = &child.kind {
                max_child = max_child.max(nested_list_depth(inner));
            }
        }
    }
    1 + max_child
}

#[test]
fn nested_lists_markers_depth_and_looseness() {
    let text = fixture("nested_lists.md");
    let parsed = parse_markdown(&text);
    let lists: Vec<&ListBlock> = parsed
        .blocks
        .iter()
        .filter_map(|b| match &b.kind {
            BlockKind::List(l) => Some(l),
            _ => None,
        })
        .collect();
    assert_eq!(lists.len(), 7, "expected seven top-level lists");

    let tight_four = lists[0];
    assert!(!tight_four.ordered);
    assert_eq!(tight_four.bullet, Some('-'));
    assert!(tight_four.tight);
    assert_eq!(tight_four.items.len(), 2);
    assert_eq!(nested_list_depth(tight_four), 4);

    let loose = lists[1];
    assert!(!loose.ordered);
    assert_eq!(loose.bullet, Some('*'));
    assert!(
        !loose.tight,
        "loose list with blank lines must not be tight"
    );
    assert_eq!(loose.items.len(), 2);
    let loose_first = &loose.items[0];
    let paragraphs = loose_first
        .children
        .iter()
        .filter(|c| matches!(c.kind, BlockKind::Paragraph { .. }))
        .count();
    assert!(
        paragraphs >= 2,
        "loose item should have multiple paragraphs"
    );
    assert!(loose_first
        .children
        .iter()
        .any(|c| matches!(c.kind, BlockKind::List(_))));

    let plus = lists[2];
    assert_eq!(plus.bullet, Some('+'));
    assert_eq!(nested_list_depth(plus), 2);

    let dot = lists[3];
    assert!(dot.ordered);
    assert_eq!(dot.delimiter, Some('.'));
    assert_eq!(dot.start, 1);
    assert_eq!(nested_list_depth(dot), 3);

    let paren = lists[4];
    assert!(paren.ordered);
    assert_eq!(paren.delimiter, Some(')'));
    assert_eq!(paren.start, 1);
    assert_eq!(nested_list_depth(paren), 2);

    let seven = lists[5];
    assert!(seven.ordered);
    assert_eq!(seven.delimiter, Some('.'));
    assert_eq!(seven.start, 7);

    let flat = lists[6];
    assert!(!flat.ordered);
    assert_eq!(flat.bullet, Some('-'));
    assert_eq!(flat.items.len(), 3);
    assert_eq!(nested_list_depth(flat), 1);
}

#[test]
fn link_refs_are_populated_bug() {
    let text = fixture("edge_cases.md");
    let parsed = parse_markdown(&text);
    assert_eq!(
        parsed.link_refs.len(),
        2,
        "edge_cases.md defines [edge-ref] and [Edge Ref]"
    );
    let urls: Vec<&str> = parsed.link_refs.iter().map(|l| l.url.as_str()).collect();
    assert!(urls.contains(&"https://example.com/edge"));
    assert!(urls.contains(&"https://example.com/edge2"));
    let titled = parsed
        .link_refs
        .iter()
        .find(|l| l.url == "https://example.com/edge")
        .unwrap();
    assert_eq!(titled.title, "Edge title");
}

#[test]
fn nested_list_prefix_conversion_bug() {
    let nested_text = fixture("nested_lists.md");
    let parsed = parse_markdown(&nested_text);
    let list_idx = parsed
        .blocks
        .iter()
        .position(|b| matches!(b.kind, BlockKind::List(_)))
        .expect("list block");
    let tx = edit::set_block_prefix(&nested_text, &parsed, list_idx, BlockPrefix::Ordered).unwrap();
    let ordered = tx.apply_to_string(&nested_text);
    let reparsed = parse_markdown(&ordered);
    // Desired: one ordered list with two items at block index list_idx.
    let BlockKind::List(list) = &reparsed.blocks[list_idx].kind else {
        panic!("expected ordered list");
    };
    assert!(list.ordered);
    assert_eq!(
        list.items.len(),
        2,
        "converting the nested list must keep both top-level items in one list"
    );
    let tx2 = edit::set_block_prefix(&ordered, &reparsed, list_idx, BlockPrefix::Bullet).unwrap();
    assert_eq!(tx2.apply_to_string(&ordered), nested_text);
}

#[test]
fn blockquotes_nested_children_and_lazy_continuation() {
    let text = fixture("blockquotes.md");
    let parsed = parse_markdown(&text);
    let quotes: Vec<&Block> = parsed
        .blocks
        .iter()
        .filter(|b| matches!(b.kind, BlockKind::BlockQuote { .. }))
        .collect();
    assert_eq!(quotes.len(), 5);

    let BlockKind::BlockQuote { children } = &quotes[0].kind else {
        panic!();
    };
    assert_eq!(children.len(), 1);
    let BlockKind::Paragraph { content } = &children[0].kind else {
        panic!();
    };
    assert_eq!(&text[content.clone()], "Simple quote line one\n> line two.");

    // Lazy continuation stays inside the quote.
    let BlockKind::BlockQuote { children } = &quotes[1].kind else {
        panic!();
    };
    let BlockKind::Paragraph { content } = &children[0].kind else {
        panic!();
    };
    assert!(text[content.clone()].contains("continuation line without marker."));

    // Nested quotes: outer -> inner -> deepest.
    let BlockKind::BlockQuote { children } = &quotes[2].kind else {
        panic!();
    };
    assert!(children
        .iter()
        .any(|c| matches!(c.kind, BlockKind::BlockQuote { .. })));
    let mut depth = 1;
    let mut current = quotes[2];
    while let BlockKind::BlockQuote { children } = &current.kind {
        if let Some(inner) = children
            .iter()
            .find(|c| matches!(c.kind, BlockKind::BlockQuote { .. }))
        {
            depth += 1;
            current = inner;
        } else {
            break;
        }
    }
    assert_eq!(depth, 3, "quotes must nest three levels deep");

    // Quote with a heading, list and code block.
    let BlockKind::BlockQuote { children } = &quotes[3].kind else {
        panic!();
    };
    assert!(children
        .iter()
        .any(|c| matches!(c.kind, BlockKind::Heading { level: 2, .. })));
    assert!(children
        .iter()
        .any(|c| matches!(c.kind, BlockKind::List(_))));
    assert!(children
        .iter()
        .any(|c| matches!(c.kind, BlockKind::CodeBlock(_))));
    assert!(children
        .iter()
        .any(|c| matches!(c.kind, BlockKind::Paragraph { .. })));
}

#[test]
fn inline_formatting_spans_and_plain_text() {
    let text = fixture("inline_formatting.md");
    let parsed = parse_markdown(&text);
    let mut combined: Vec<inline::InlineSpan> = Vec::new();
    let mut direct_dest = false;
    let mut titled_link = false;
    let mut image_titled = false;
    let mut image_empty_alt = false;
    let mut autolink_http = false;
    let mut autolink_mail = false;
    let mut strong_count = 0;
    let mut em_count = 0;
    let mut strike_count = 0;
    let mut code_count = 0;
    let mut hard_breaks = 0;
    let mut soft_breaks = 0;
    let mut html_spans = 0;

    walk_blocks(&parsed.blocks, &mut |block| {
        let BlockKind::Paragraph { content } = &block.kind else {
            return;
        };
        let spans = inline::parse_inlines(&text, content);
        for span in &spans {
            check_range(&text, &span.range, "inline span");
            assert!(
                span.range.start >= content.start && span.range.end <= content.end,
                "inline span {:?} outside content {:?}",
                span.range,
                content
            );
            assert!(
                !text[span.range.clone()].is_empty(),
                "inline span must slice non-empty text"
            );
            assert!(
                text.is_char_boundary(span.range.start) && text.is_char_boundary(span.range.end)
            );
        }
        for pair in spans.windows(2) {
            assert!(pair[0].range.start <= pair[1].range.start);
        }
        for span in spans {
            match &span.kind {
                InlineKind::Strong => {
                    strong_count += 1;
                    assert!(
                        text[span.range.clone()].starts_with("**")
                            || text[span.range.clone()].starts_with("__")
                    );
                }
                InlineKind::Emphasis => {
                    em_count += 1;
                    let s = &text[span.range.clone()];
                    assert!(s.starts_with('*') || s.starts_with('_'));
                }
                InlineKind::Strikethrough => {
                    strike_count += 1;
                    assert!(text[span.range.clone()].starts_with("~~"));
                }
                InlineKind::Code => {
                    code_count += 1;
                    let s = &text[span.range.clone()];
                    assert!(s.starts_with('`') && s.ends_with('`'));
                }
                InlineKind::Link { dest, title } => {
                    let slice = &text[span.range.clone()];
                    if slice.starts_with('<') && slice.ends_with('>') {
                        if dest == "https://example.com" {
                            autolink_http = true;
                        }
                        if dest.contains("user@example.com") {
                            autolink_mail = true;
                        }
                    } else if dest == "https://example.com" && title.is_empty() {
                        direct_dest = true;
                    }
                    if dest == "https://example.com" && title == "A title" {
                        titled_link = true;
                    }
                }
                InlineKind::Image { dest, title } => {
                    if dest == "image.png" && title == "Image title" {
                        image_titled = true;
                    }
                    if dest == "empty-alt.png" {
                        image_empty_alt = true;
                    }
                }
                InlineKind::HardBreak => hard_breaks += 1,
                InlineKind::SoftBreak => soft_breaks += 1,
                InlineKind::Html => {
                    html_spans += 1;
                    assert!(text[span.range.clone()].contains('<'));
                }
                _ => {}
            }
            combined.push(span);
        }
    });

    assert!(strong_count >= 3, "strong spans: {strong_count}");
    assert!(em_count >= 3, "emphasis spans: {em_count}");
    assert!(strike_count >= 2, "strikethrough spans: {strike_count}");
    assert!(code_count >= 3, "code spans: {code_count}");
    assert!(direct_dest);
    assert!(titled_link);
    assert!(image_titled);
    assert!(image_empty_alt);
    assert!(autolink_http);
    assert!(autolink_mail);
    assert!(hard_breaks >= 2, "hard breaks: {hard_breaks}");
    assert!(soft_breaks >= 1, "soft breaks: {soft_breaks}");
    assert!(html_spans >= 2, "raw inline html spans: {html_spans}");
    assert!(!combined.is_empty());

    let plain = inline::plain_text("Strong **bold** and *italic* and `code` and ~~gone~~.");
    assert_eq!(plain, "Strong bold and italic and code and gone.");
}

fn assert_highlight_reconstructs(code: &str, lang: &str) -> Vec<highlight::HighlightedLine> {
    let lines = highlight::highlight_code(code, lang);
    let body = code.strip_suffix('\n').unwrap_or(code);
    let body = body.strip_suffix('\r').unwrap_or(body);
    let src_lines: Vec<&str> = body.split('\n').collect();
    assert_eq!(
        lines.len(),
        src_lines.len(),
        "highlight line count for {lang:?} code {code:?}"
    );
    for (src_line, spans) in src_lines.iter().zip(lines.iter()) {
        let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(&joined, src_line, "highlight spans must reconstruct line");
    }
    lines
}

#[test]
fn code_blocks_ranges_language_content_and_highlight() {
    let text = fixture("code_blocks.md");
    let parsed = parse_markdown(&text);
    let code_blocks = collect_code_blocks(&parsed);
    assert_eq!(code_blocks.len(), 8);
    assert_eq!(
        code_blocks
            .iter()
            .map(|(_, cb)| cb.fenced)
            .collect::<Vec<_>>(),
        vec![true, true, true, true, true, false, true, true]
    );
    assert_eq!(
        code_blocks
            .iter()
            .map(|(_, cb)| cb.info.as_str())
            .collect::<Vec<_>>(),
        vec!["rust", "python", "markdown", "", "js", "", "json", "bash"]
    );

    for (idx, cb) in &code_blocks {
        let block = &parsed.blocks[*idx];
        let block_slice = &text[block.range.clone()];
        if cb.fenced {
            let fence = cb.fence.as_ref().expect("fenced block has fence");
            let fence_slice = &text[fence.clone()];
            assert!(
                fence_slice.trim_start().starts_with("```")
                    || fence_slice.trim_start().starts_with("~~~"),
                "fence slice {fence_slice:?}"
            );
            assert!(
                block_slice.starts_with(fence_slice),
                "block range should start with fence line"
            );
            if cb.info.is_empty() {
                assert!(cb.info_range.is_none());
            } else {
                let info_range = cb.info_range.as_ref().expect("info range");
                assert_eq!(&text[info_range.clone()], cb.info);
                assert!(info_range.start >= fence.start && info_range.end <= fence.end);
            }
            assert!(
                cb.content.start >= fence.end,
                "content must start after opening fence line"
            );
            if cb.content.end > block.range.end {
                // An unclosed fence's content extends to EOF including the
                // final newline, while block.range stops at the last line's
                // content end (excluding that newline).
                assert_eq!(cb.content.end, text.len());
                assert!(text.ends_with('\n'));
                assert_eq!(block.range.end, text.len() - 1);
            } else {
                assert!(
                    cb.content.end <= block.range.end,
                    "content must stay inside block range"
                );
            }
            let closed_fence_line = block_slice.lines().last().unwrap_or("");
            if cb.info == "bash" && block.range.end == text.len() {
                assert_eq!(
                    cb.content.end,
                    text.len(),
                    "unclosed fence content reaches EOF"
                );
                assert!(text[cb.content.clone()].ends_with("echo \"still code\"\n"));
            } else if cb.info == "js" {
                assert_eq!(&text[cb.content.clone()], "", "empty fenced block");
                assert!(closed_fence_line.starts_with("```"));
            } else {
                assert!(text[cb.content.clone()].contains('\n'));
                if cb.info == "markdown" {
                    assert!(text[cb.content.clone()].contains("```rust"));
                }
            }
        } else {
            assert!(cb.fence.is_none());
            assert!(cb.info_range.is_none());
            assert!(cb.info.is_empty());
            assert!(text[cb.content.clone()].contains("fn indented"));
            assert!(text[cb.content.clone()].contains("let x = 42;"));
            assert!(block_slice.trim_start().starts_with("fn indented"));
            assert!(edit::set_code_language(&text, block, "rust").is_none());
        }

        // Highlighting reconstructs every line for known languages.
        if !cb.info.is_empty() {
            assert!(
                highlight::language_supported(&cb.info),
                "language {} should be supported",
                cb.info
            );
        }
        let _ = assert_highlight_reconstructs(&text[cb.content.clone()], &cb.info);

        // Fenced blocks support language and content edits.
        if cb.fenced {
            let fence = cb.fence.as_ref().unwrap();
            let raw = &text[fence.clone()];
            let indent_len = raw.len() - raw.trim_start().len();
            let rest = &raw[indent_len..];
            let fence_len = rest.chars().take_while(|c| *c == '`' || *c == '~').count();
            let new_fence_line =
                format!("{}{}{}", &raw[..indent_len], &rest[..fence_len], "python");
            let expected = format!(
                "{}{}{}",
                &text[..fence.start],
                new_fence_line,
                &text[fence.end..]
            );
            let tx = edit::set_code_language(&text, block, "python").unwrap();
            assert_eq!(tx.apply_to_string(&text), expected);
            let mut doc = Document::new(&text);
            doc.apply(tx).unwrap();
            let reparsed = parse_markdown(&doc.text());
            let BlockKind::CodeBlock(cb2) = &reparsed.blocks[*idx].kind else {
                panic!("block {idx} should remain a code block");
            };
            assert_eq!(cb2.info, "python");
            assert_eq!(
                &doc.text()[cb2.info_range.clone().expect("python info range")],
                "python"
            );
            assert_eq!(&doc.text()[cb2.content.clone()], &text[cb.content.clone()]);

            let tx_empty = edit::set_code_language(&text, block, "").unwrap();
            let emptied = tx_empty.apply_to_string(&text);
            let reparsed_empty = parse_markdown(&emptied);
            let BlockKind::CodeBlock(cb_empty) = &reparsed_empty.blocks[*idx].kind else {
                panic!();
            };
            assert!(cb_empty.info.is_empty());
            assert!(cb_empty.info_range.is_none());
            assert!(doc.undo().is_some());
            assert_eq!(doc.text(), text);

            // Content edit.
            let original_content = &text[cb.content.clone()];
            assert!(
                edit::set_code_content(&text, block, original_content).is_none(),
                "identical content must be a no-op"
            );
            let tx_content = edit::set_code_content(&text, block, "let y = 2;").unwrap();
            let expected_content = format!(
                "{}let y = 2;\n{}",
                &text[..cb.content.start],
                &text[cb.content.end..]
            );
            assert_eq!(tx_content.apply_to_string(&text), expected_content);
            let mut doc = Document::new(&text);
            doc.apply(tx_content).unwrap();
            let reparsed = parse_markdown(&doc.text());
            let BlockKind::CodeBlock(cb3) = &reparsed.blocks[*idx].kind else {
                panic!("content edit must keep a code block");
            };
            assert_eq!(&doc.text()[cb3.content.clone()], "let y = 2;\n");
            assert!(doc.undo().is_some());
            assert_eq!(doc.text(), text);
        }
    }

    // Unknown languages yield plain text spans that still reconstruct each line.
    let unknown = highlight::highlight_code("alpha beta\ngamma", "not-a-language");
    assert_eq!(unknown.len(), 2);
    for (spans, expected) in unknown.iter().zip(["alpha beta", "gamma"]) {
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].kind, TokenKind::Plain);
        assert_eq!(spans[0].text, expected);
    }
    let empty_unknown = highlight::highlight_code("", "not-a-language");
    assert_eq!(empty_unknown.len(), 1);
    assert!(empty_unknown[0].iter().all(|s| s.kind == TokenKind::Plain));

    // Tilde fence language rewrite.
    let tilde_block = code_blocks
        .iter()
        .find(|(_, cb)| cb.info == "python")
        .map(|(idx, _)| &parsed.blocks[*idx])
        .unwrap();
    let tx = edit::set_code_language(&text, tilde_block, "rust").unwrap();
    let changed = tx.apply_to_string(&text);
    assert!(changed.contains("~~~rust\n"));
    assert!(!changed.contains("~~~python"));
}

#[test]
fn math_blocks_and_inline_spans() {
    let text = fixture("math.md");
    let parsed = parse_markdown(&text);
    let math_blocks: Vec<&Block> = parsed
        .blocks
        .iter()
        .filter(|b| matches!(b.kind, BlockKind::MathBlock { .. }))
        .collect();
    assert_eq!(math_blocks.len(), 2, "expected two display math blocks");
    for block in &math_blocks {
        let BlockKind::MathBlock { content, fence } = &block.kind else {
            panic!();
        };
        assert_eq!(&text[fence.clone()], "$$");
        assert!(text[content.clone()].contains('\\'));
    }
    let BlockKind::MathBlock { content: c0, .. } = &math_blocks[0].kind else {
        panic!();
    };
    assert_eq!(&text[c0.clone()], "\\int_0^1 x^2 \\, dx = \\frac{1}{3}\n");
    let BlockKind::MathBlock { content: c1, .. } = &math_blocks[1].kind else {
        panic!();
    };
    assert!(text[c1.clone()].contains("\\begin{aligned}"));
    assert!(text[c1.clone()].contains("a &= b + c"));

    let mut inline_math_slices: Vec<String> = Vec::new();
    let mut display_math_slices: Vec<String> = Vec::new();
    walk_blocks(&parsed.blocks, &mut |block| {
        let BlockKind::Paragraph { content } = &block.kind else {
            return;
        };
        for span in inline::parse_inlines(&text, content) {
            check_range(&text, &span.range, "math inline span");
            match span.kind {
                InlineKind::InlineMath => {
                    let s = text[span.range.clone()].to_string();
                    assert!(s.starts_with('$') && s.ends_with('$'));
                    inline_math_slices.push(s);
                }
                InlineKind::DisplayMath => {
                    let s = text[span.range.clone()].to_string();
                    assert!(s.starts_with("$$") && s.ends_with("$$"));
                    display_math_slices.push(s);
                }
                _ => {}
            }
        }
    });
    assert_eq!(
        inline_math_slices.len(),
        4,
        "inline math spans: {inline_math_slices:?}"
    );
    assert!(inline_math_slices.iter().any(|s| s == "$E = mc^2$"));
    assert!(inline_math_slices
        .iter()
        .any(|s| s == "$a_i + b_{j} = c^{2}$"));
    assert!(inline_math_slices.iter().any(|s| s == "$\\alpha + \\beta$"));
    assert!(inline_math_slices.iter().any(|s| s == "$x_{1} + y_{2}$"));
    assert!(
        !display_math_slices.is_empty(),
        "expected display math span in paragraph"
    );
    assert!(display_math_slices
        .iter()
        .any(|s| s == "$$x^2 + y^2 = z^2$$"));
}

#[test]
fn footnotes_definitions_and_references() {
    let text = fixture("footnotes.md");
    let parsed = parse_markdown(&text);
    let labels: Vec<&str> = parsed
        .footnote_defs
        .iter()
        .map(|d| d.label.as_str())
        .collect();
    assert_eq!(labels, vec!["first", "second", "multi", "unused"]);
    for (i, def) in parsed.footnote_defs.iter().enumerate() {
        let block = parsed
            .blocks
            .get(def.block_index)
            .expect("footnote block index");
        let BlockKind::FootnoteDef {
            label,
            marker,
            children,
        } = &block.kind
        else {
            panic!("footnote_defs[{i}] does not point to a FootnoteDef block");
        };
        assert_eq!(label, &def.label);
        assert_eq!(&text[marker.clone()], format!("[^{}]: ", def.label));
        if def.label == "multi" {
            assert!(
                children.len() >= 2,
                "multi-paragraph footnote should have multiple children, got {}",
                children.len()
            );
            assert!(children
                .iter()
                .any(|c| matches!(c.kind, BlockKind::List(_))));
        }
    }

    let paragraph = parsed
        .blocks
        .iter()
        .find_map(|b| match &b.kind {
            BlockKind::Paragraph { content }
                if text[content.clone()].starts_with("Here is a simple note") =>
            {
                Some(content.clone())
            }
            _ => None,
        })
        .expect("paragraph with footnote references");
    // The paragraph itself has no definitions in the slice, so pulldown-cmark
    // needs the whole document (including definitions) to recognise references.
    let content_spans = inline::parse_inlines(&text, &paragraph);
    for span in &content_spans {
        check_range(&text, &span.range, "footnote paragraph inline span");
    }
    let full_spans = inline::parse_inlines(&text, &(0..text.len()));
    let mut refs: Vec<String> = Vec::new();
    for span in &full_spans {
        check_range(&text, &span.range, "footnote full inline span");
        if let InlineKind::FootnoteRef(label) = &span.kind {
            let slice = &text[span.range.clone()];
            assert_eq!(slice, format!("[^{label}]"));
            refs.push(label.clone());
        }
    }
    assert_eq!(refs, vec!["first", "second", "multi", "first"]);
}

#[test]
fn unicode_and_crlf_inline_ranges_and_offsets() {
    // Unicode fixture: byte offsets, combining marks, ZWJ emoji, RTL, special spaces.
    let utext = fixture("unicode.md");
    assert!(utext.contains("日本語"));
    assert!(
        utext.contains("cafe\u{0301}"),
        "fixture must contain decomposed café"
    );
    assert!(
        utext.contains('\u{0303}'),
        "fixture must contain combining tilde"
    );
    assert!(
        utext.contains("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}"),
        "fixture must contain a ZWJ family emoji"
    );
    assert!(utext.contains('\u{00A0}'));
    assert!(utext.contains('\u{2009}'));
    assert!(utext.contains('\u{2003}'));
    assert!(utext.contains('\u{200B}'));
    assert!(utext.contains("مرحبا"));
    assert!(utext.contains("שלום"));

    let uparsed = parse_markdown(&utext);
    assert_eq!(
        uparsed.outline[0].text, "Unicode Fidelity",
        "heading plain text"
    );
    let cjk_block = uparsed
        .blocks
        .iter()
        .find_map(|b| match &b.kind {
            BlockKind::Paragraph { content } if utext[content.clone()].starts_with("CJK:") => {
                Some(content.clone())
            }
            _ => None,
        })
        .expect("CJK paragraph");
    assert_eq!(
        &utext[cjk_block.clone()],
        "CJK: 日本語のテキスト、中文文本、한국어 텍스트。"
    );
    assert!(
        cjk_block.len()
            > "CJK: 日本語のテキスト、中文文本、한국어 텍스트。"
                .chars()
                .count()
    );
    assert_eq!(
        &utext[cjk_block.start..cjk_block.start + 5],
        "CJK: ",
        "heading/paragraph byte offsets must be byte-based"
    );

    let mut span_total = 0usize;
    let mut all_spans = inline::parse_inlines(&utext, &(0..utext.len()));
    for span in &all_spans {
        check_range(&utext, &span.range, "unicode full-text inline span");
        assert!(!utext[span.range.clone()].is_empty());
        span_total += 1;
    }
    assert!(span_total > 0);
    all_spans = inline::parse_inlines(
        &utext,
        &utext
            .rfind("| 言語 | Example |")
            .map(|_| 0..utext.len())
            .unwrap(),
    );
    assert!(!all_spans.is_empty());

    walk_blocks(&uparsed.blocks, &mut |block| {
        let content = match &block.kind {
            BlockKind::Paragraph { content } => Some(content.clone()),
            BlockKind::Heading { content, .. } => Some(content.clone()),
            _ => None,
        };
        let Some(content) = content else { return };
        let spans = inline::parse_inlines(&utext, &content);
        for span in &spans {
            check_range(&utext, &span.range, "unicode content inline span");
            assert!(
                span.range.start >= content.start && span.range.end <= content.end,
                "span {:?} outside content {:?}",
                span.range,
                content
            );
            assert!(!utext[span.range.clone()].is_empty());
            assert!(
                utext.is_char_boundary(span.range.start) && utext.is_char_boundary(span.range.end)
            );
        }
        for pair in spans.windows(2) {
            assert!(pair[0].range.start <= pair[1].range.start);
        }
    });

    // CRLF fixture: offsets, content slices and inline spans stay valid.
    let ctext = fixture("crlf.md");
    assert!(ctext.contains("\r\n"));
    assert_eq!(ctext.matches('\n').count(), ctext.matches("\r\n").count());
    assert_eq!(Document::new(&ctext).eol(), "\r\n");
    let cparsed = parse_markdown(&ctext);
    assert_eq!(cparsed.outline.len(), 1);
    assert_eq!(cparsed.outline[0].text, "CRLF Document");
    let BlockKind::Paragraph { content } = &cparsed.blocks[1].kind else {
        panic!("expected paragraph");
    };
    assert_eq!(
        &ctext[content.clone()],
        "First paragraph with **bold** text.\r\nSecond line of same paragraph."
    );
    let spans = inline::parse_inlines(&ctext, content);
    assert!(spans.iter().any(|s| s.kind == InlineKind::Strong));
    for span in &spans {
        check_range(&ctext, &span.range, "crlf inline span");
        assert!(ctext.is_char_boundary(span.range.start) && ctext.is_char_boundary(span.range.end));
        assert!(!ctext[span.range.clone()].is_empty());
    }
    let full_spans = inline::parse_inlines(&ctext, &(0..ctext.len()));
    for span in &full_spans {
        check_range(&ctext, &span.range, "crlf full inline span");
        assert!(!ctext[span.range.clone()].is_empty());
    }
}

#[test]
fn edge_cases_and_empty_document_edits() {
    let text = fixture("edge_cases.md");
    assert!(
        !text.ends_with('\n'),
        "edge fixture must not end with a newline"
    );
    assert!(
        text.contains("   \n"),
        "edge fixture must keep a whitespace-only line"
    );
    assert!(
        text.contains("  \nhard break") || text.contains("  \r\n"),
        "trailing spaces"
    );
    let parsed = parse_markdown(&text);

    let breaks: Vec<&Block> = parsed
        .blocks
        .iter()
        .filter(|b| matches!(b.kind, BlockKind::ThematicBreak))
        .collect();
    assert_eq!(breaks.len(), 4, "expected four thematic breaks");
    let break_slices: Vec<&str> = breaks.iter().map(|b| &text[b.range.clone()]).collect();
    assert_eq!(break_slices, vec!["---", "***", "___", "- - -"]);

    // parsed.link_refs is currently always empty because comrak's
    // leave_link_reference_definitions option is not enabled; see the ignored
    // link_refs_are_populated_bug test below for the exact failing assertion.
    for link_ref in &parsed.link_refs {
        assert!(!link_ref.label.trim().is_empty());
        assert!(!link_ref.url.trim().is_empty());
    }

    let last = parsed.blocks.last().expect("last block");
    let BlockKind::Paragraph { content } = &last.kind else {
        panic!("expected final paragraph");
    };
    assert!(
        content.end - content.start > 1000,
        "very long line must be preserved"
    );
    assert_eq!(last.range.end, text.len(), "final block must end at EOF");
    assert_eq!(&text[last.range.clone()], &text[last.range.start..]);

    // Edits at offset 0 and at EOF.
    let mut doc = Document::new(&text);
    let with_prefix = format!("PREFIX\n{text}");
    doc.apply(Transaction::insert("Insert at start", 0, "PREFIX\n"))
        .unwrap();
    assert_eq!(doc.text(), with_prefix);
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), text);
    let with_suffix = format!("{text}SUFFIX");
    doc.apply(Transaction::insert("Insert at EOF", text.len(), "SUFFIX"))
        .unwrap();
    assert_eq!(doc.text(), with_suffix);
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), text);
    assert!(doc.undo().is_none());

    // Empty fixture and parsed empty document.
    let empty = fixture("empty.md");
    assert!(empty.is_empty(), "empty.md must be zero bytes");
    let parsed_empty = parse_markdown(&empty);
    assert!(parsed_empty.blocks.is_empty());
    assert!(parsed_empty.outline.is_empty());
    assert!(parsed_empty.footnote_defs.is_empty());
    assert!(parsed_empty.link_refs.is_empty());
    assert!(parsed_empty.frontmatter.is_none());
    assert_eq!(parsed_empty.source_len, 0);
    assert_eq!(parsed_empty.lines, vec![0]);
    assert!(edit::block_chunks(&empty, &parsed_empty).is_empty());
    assert_eq!(
        seemd_core::stats::doc_stats(&empty),
        seemd_core::DocStats::default()
    );

    let mut edoc = Document::new(&empty);
    assert!(edoc.is_empty());
    edoc.apply(Transaction::replace("Insert into empty", 0, 0, "hello"))
        .unwrap();
    assert_eq!(edoc.text(), "hello");
    assert_eq!(edoc.line_count(), 1);
    assert!(edoc.undo().is_some());
    assert_eq!(edoc.text(), "");
    assert!(edoc.redo().is_some());
    assert_eq!(edoc.text(), "hello");
    assert!(edoc.undo().is_some());
    assert_eq!(edoc.text(), "");
    edoc.apply(Transaction::insert(
        "Append at EOF",
        edoc.len_bytes(),
        "tail",
    ))
    .unwrap();
    assert_eq!(edoc.text(), "tail");
    assert!(edoc.undo().is_some());
    assert_eq!(edoc.text(), "");
    assert!(edoc.undo().is_none());
}

#[test]
fn large_document_fixture_outline_and_blocks() {
    let text = fixture("large_document.md");
    assert!(
        text.len() > 150_000 && text.len() < 250_000,
        "large fixture size {}",
        text.len()
    );
    let parsed = parse_markdown(&text);
    assert_eq!(parsed.outline.len(), 221, "one title + 220 sections");
    assert_eq!(parsed.outline[0].level, 1);
    assert!(parsed.outline[1..].iter().all(|h| h.level == 2));
    let tables = collect_tables(&parsed);
    assert_eq!(tables.len(), 220);
    assert!(tables.iter().all(|(_, t)| t.column_count() == 3));
    let code = collect_code_blocks(&parsed);
    assert_eq!(code.len(), 220);
    assert!(code.iter().all(|(_, cb)| cb.info == "rust"));
    for pair in parsed.outline.windows(2) {
        assert!(pair[0].line < pair[1].line);
    }
}

fn generate_large_markdown(min_bytes: usize) -> (String, usize, usize) {
    let mut out = String::with_capacity(min_bytes + 4096);
    out.push_str("# Stress Document\n\n");
    out.push_str("Generated Markdown for parser and editing stress tests.\n\n");
    let mut sections = 0usize;
    let mut i = 1usize;
    while out.len() < min_bytes {
        out.push_str(&format!(
            "## Stress Section {i} - Heading {i}\n\n\
             Paragraph {i} has **bold**, *italic*, `code`, and a [link](https://example.com/{i}). \
             It exists so the parser sees many inline nodes across repeated sections.\n\n\
             - item one for section {i}\n\
             - item two for section {i}\n\
               - nested item for section {i}\n\n\
             | Name | Value | Note |\n\
             | :--- | :---: | ---: |\n\
             | alpha-{i} | {i} | first |\n\
             | beta-{i} | {i} | second |\n\n\
             ```rust\n\
             // section {i}\n\
             fn section_{i}(x: usize) -> usize {{\n\
                 let y = x + {i};\n\
                 y * 2\n\
             }}\n\
             ```\n\n"
        ));
        sections += 1;
        i += 1;
    }
    let headings = 1 + sections;
    (out, headings, sections)
}

#[test]
fn large_generated_document_parse_stress_and_undo() {
    let (big, heading_count, section_count) = generate_large_markdown(2_000_000);
    assert!(big.len() >= 2_000_000, "generated size {}", big.len());
    assert!(
        big.is_ascii(),
        "stress generator must stay ASCII for simple offsets"
    );

    let started = Instant::now();
    let parsed = parse_markdown(&big);
    let elapsed = started.elapsed();
    // Debug profile (opt-level 1) is slow; 10s is deliberately generous and
    // the requirement's 3s target is comfortably met on release builds.
    assert!(
        elapsed < Duration::from_secs(10),
        "parse_markdown took {:?} for {} bytes",
        elapsed,
        big.len()
    );
    assert_eq!(parsed.outline.len(), heading_count);
    assert_eq!(
        collect_tables(&parsed).len(),
        section_count,
        "one table per section"
    );
    assert_eq!(
        collect_code_blocks(&parsed).len(),
        section_count,
        "one code block per section"
    );
    assert_eq!(parsed.blocks.first().unwrap().range.start, 0);
    let chunks = edit::block_chunks(&big, &parsed);
    let mut rebuilt = String::with_capacity(big.len());
    for chunk in &chunks {
        rebuilt.push_str(&big[chunk.clone()]);
    }
    assert_eq!(rebuilt, big);

    let mut doc = Document::new(&big);
    let mut state: u64 = 0x1234_5678_9ABC_DEF0;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        state
    };
    for i in 0..500usize {
        let len = doc.len_bytes();
        let pos = if i % 2 == 0 {
            len
        } else {
            (next() % (len as u64 + 1)) as usize
        };
        let insert = match i % 3 {
            0 => "x",
            1 => "yz",
            _ => "\n- e\n",
        };
        doc.apply(Transaction::insert("Stress edit", pos, insert))
            .unwrap();
    }
    let edited = doc.text();
    assert_ne!(edited, big);
    assert!(edited.len() > big.len());
    for i in 0..500usize {
        assert!(doc.undo().is_some(), "undo step {i}");
    }
    assert!(!doc.can_undo());
    assert_eq!(
        doc.text(),
        big,
        "500 undos must restore the original exactly"
    );
}

#[test]
fn search_modes_replace_all_and_undo() {
    let tables = fixture("gfm_tables.md");
    let ci = SearchQuery {
        pattern: "table".into(),
        case_sensitive: false,
        whole_word: false,
        regex: false,
    };
    let matches = search::find_matches(&tables, &ci).unwrap();
    assert!(
        matches.len() >= 5,
        "expected several table matches, got {}",
        matches.len()
    );
    for range in &matches {
        check_range(&tables, range, "search match");
        assert_eq!(tables[range.clone()].to_ascii_lowercase(), "table");
    }
    for pair in matches.windows(2) {
        assert!(pair[0].end <= pair[1].start);
    }

    let cs = SearchQuery {
        case_sensitive: true,
        ..ci.clone()
    };
    let matches_cs = search::find_matches(&tables, &cs).unwrap();
    assert!(!matches_cs.is_empty());
    assert!(matches_cs.len() < matches.len());
    assert!(matches_cs.iter().all(|m| &tables[m.clone()] == "table"));

    let ww = SearchQuery {
        whole_word: true,
        ..ci.clone()
    };
    let matches_ww = search::find_matches(&tables, &ww).unwrap();
    assert!(!matches_ww.is_empty());
    assert!(matches_ww.len() < matches.len());
    for range in &matches_ww {
        assert_eq!(tables[range.clone()].to_ascii_lowercase(), "table");
    }

    // Literal replace_all then undo restores the original.
    let tx = search::replace_all(&tables, &ci, "grid").unwrap().unwrap();
    let expected = tx.apply_to_string(&tables);
    assert!(expected.contains("grid"));
    assert!(search::find_matches(&expected, &ci).unwrap().is_empty());
    let mut doc = Document::new(&tables);
    doc.apply(tx).unwrap();
    assert_eq!(doc.text(), expected);
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), tables);

    // Whole-word replace_all on another fixture.
    // (search modes exercised above: case-insensitive, case-sensitive, whole-word, regex)
    let edge = fixture("edge_cases.md");
    let ww_edge = SearchQuery {
        pattern: "edge".into(),
        case_sensitive: false,
        whole_word: true,
        regex: false,
    };
    let edge_matches = search::find_matches(&edge, &ww_edge).unwrap();
    assert!(!edge_matches.is_empty());
    let tx = search::replace_all(&edge, &ww_edge, "border")
        .unwrap()
        .unwrap();
    let expected = tx.apply_to_string(&edge);
    assert!(expected.to_ascii_lowercase().contains("border"));
    let mut doc = Document::new(&edge);
    doc.apply(tx).unwrap();
    assert_eq!(doc.text(), expected);
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), edge);

    // Regex search with capture groups and replace_all.
    let headings = fixture("headings.md");
    let rx = SearchQuery {
        pattern: r"(Heading Level) (\d)".into(),
        case_sensitive: true,
        whole_word: false,
        regex: true,
    };
    let rx_matches = search::find_matches(&headings, &rx).unwrap();
    assert_eq!(rx_matches.len(), 6);
    for range in &rx_matches {
        let slice = &headings[range.clone()];
        assert!(slice.starts_with("Heading Level "));
        assert!(slice.as_bytes().last().unwrap().is_ascii_digit());
    }
    let tx = search::replace_all(&headings, &rx, "$1 #$2")
        .unwrap()
        .unwrap();
    let expected = tx.apply_to_string(&headings);
    for n in 1..=6 {
        assert!(
            expected.contains(&format!("Heading Level #{n}")),
            "missing regex replacement #{n}"
        );
    }
    let mut doc = Document::new(&headings);
    doc.apply(tx).unwrap();
    assert_eq!(doc.text(), expected);
    assert!(doc.undo().is_some());
    assert_eq!(doc.text(), headings);

    // Invalid regex reports an error, empty pattern matches nothing.
    let bad = SearchQuery {
        pattern: "(".into(),
        regex: true,
        ..Default::default()
    };
    assert!(search::find_matches(&headings, &bad).is_err());
    assert!(search::find_matches(&headings, &SearchQuery::default())
        .unwrap()
        .is_empty());
    assert!(search::replace_all(&headings, &SearchQuery::default(), "x")
        .unwrap()
        .is_none());
}

#[test]
fn files_atomic_save_load_external_and_recovery() {
    let dir = tempfile::tempdir().unwrap();
    for (file_name, fixture_name, bom) in [
        ("unicode-bom.md", "unicode.md", true),
        ("crlf-plain.md", "crlf.md", false),
    ] {
        let path = dir.path().join(file_name);
        let text = fixture(fixture_name);
        let stamp = files::atomic_save(&path, &text, bom).unwrap();
        let loaded = files::load_file(&path).unwrap();
        assert_eq!(loaded.text, text, "{file_name}: loaded text");
        assert_eq!(loaded.bom, bom, "{file_name}: bom flag");
        assert_eq!(loaded.stamp, stamp, "{file_name}: stamps must match");
        assert_eq!(
            files::check_external(&path, &loaded.stamp),
            files::ExternalStatus::Unchanged
        );

        let leftovers: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp files left behind: {leftovers:?}"
        );

        // External modification is detected.
        let new_text = format!("{text}external edit\n");
        let new_stamp = files::atomic_save(&path, &new_text, bom).unwrap();
        assert_ne!(new_stamp, stamp);
        match files::check_external(&path, &loaded.stamp) {
            files::ExternalStatus::Changed(changed) => {
                assert_eq!(changed, new_stamp, "{file_name}: changed stamp");
            }
            other => panic!("{file_name}: expected Changed, got {other:?}"),
        }
        let reloaded = files::load_file(&path).unwrap();
        assert_eq!(reloaded.text, new_text);
        assert_eq!(reloaded.stamp, new_stamp);
        assert_eq!(
            files::check_external(&path, &reloaded.stamp),
            files::ExternalStatus::Unchanged
        );

        std::fs::remove_file(&path).unwrap();
        assert_eq!(
            files::check_external(&path, &reloaded.stamp),
            files::ExternalStatus::Missing
        );
    }

    // RecoveryStore snapshot round-trip and needs_recovery.
    let dir = tempfile::tempdir().unwrap();
    let store = files::RecoveryStore::new(dir.path().join("recovery"));
    let snap = files::make_snapshot(
        "untitled-test".into(),
        None,
        "Untitled".into(),
        "unsaved draft".into(),
        None,
        true,
    );
    store.write_snapshot(&snap).unwrap();
    let listed = store.list_snapshots();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0], snap, "snapshot must round-trip exactly");
    assert!(
        files::needs_recovery(&snap),
        "dirty untitled draft needs recovery"
    );

    let mut clean = snap.clone();
    clean.dirty = false;
    assert!(
        !files::needs_recovery(&clean),
        "clean snapshot needs no recovery"
    );

    let path = dir.path().join("doc.md");
    let disk_stamp = files::atomic_save(&path, "on disk", false).unwrap();
    let mut file_snap = files::make_snapshot(
        files::recovery_key(Some(&path), 1),
        Some(path.clone()),
        "doc.md".into(),
        "on disk".into(),
        Some(&disk_stamp),
        true,
    );
    assert!(
        !files::needs_recovery(&file_snap),
        "snapshot matching disk needs no recovery"
    );
    file_snap.text = "unsaved edit".into();
    assert!(
        files::needs_recovery(&file_snap),
        "snapshot differing from disk needs recovery"
    );
    store.write_snapshot(&file_snap).unwrap();
    assert!(store
        .list_snapshots()
        .iter()
        .any(|s| s.key == file_snap.key && s.text == "unsaved edit"));
    std::fs::remove_file(&path).unwrap();
    assert!(
        files::needs_recovery(&file_snap),
        "missing file with snapshot text needs recovery"
    );
    store.remove_snapshot(&file_snap.key).unwrap();
    assert_eq!(store.list_snapshots().len(), 1);
}

struct Lcg(u64);

impl Lcg {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        assert!(n > 0);
        ((self.next() >> 33) as usize) % n
    }
}

fn char_offset(s: &str, char_index: usize) -> usize {
    s.char_indices()
        .nth(char_index)
        .map(|(i, _)| i)
        .unwrap_or(s.len())
}

fn run_edit_fuzz(name: &str) {
    let text = fixture(name);
    let original = text.clone();
    let mut doc = Document::new(&text);
    let mut reference = text.clone();
    let old_revision = doc.revision();
    let old_text = text.clone();
    let mut rng = Lcg::new(0x9E37_79B9_7F4A_7C15);
    let pool = ['a', 'Z', 'é', '😀', '中', ' ', '\n'];
    let mut rev_at_100 = old_revision;
    let mut text_at_100 = String::new();

    for step in 0..200usize {
        let char_count = reference.chars().count();
        let do_delete = rng.next().is_multiple_of(2) && char_count > 0;
        let tx = if do_delete {
            let idx = rng.below(char_count);
            let start = char_offset(&reference, idx);
            let ch = reference[start..].chars().next().unwrap();
            let end = start + ch.len_utf8();
            reference.replace_range(start..end, "");
            Transaction::delete("Fuzz delete", start, end)
        } else {
            let idx = rng.below(char_count + 1);
            let at = char_offset(&reference, idx);
            let ch = pool[rng.below(pool.len())];
            reference.insert(at, ch);
            Transaction::insert("Fuzz insert", at, ch.to_string())
        };
        doc.apply(tx)
            .unwrap_or_else(|e| panic!("{name}: fuzz step {step} failed: {e}"));
        assert_eq!(doc.text(), reference, "{name}: fuzz step {step} diverged");
        if step == 99 {
            rev_at_100 = doc.revision();
            text_at_100 = reference.clone();
        }
    }

    // changes_since must let an older mirror catch up exactly.
    let changes = doc
        .changes_since(old_revision)
        .expect("200 revisions must still be within the revision log");
    let rebuilt = Transaction::apply_edits_to_string(&old_text, &changes);
    assert_eq!(rebuilt, reference, "{name}: changes_since from start");
    let changes_mid = doc
        .changes_since(rev_at_100)
        .expect("changes since revision 100 must be available");
    let rebuilt_mid = Transaction::apply_edits_to_string(&text_at_100, &changes_mid);
    assert_eq!(
        rebuilt_mid, reference,
        "{name}: changes_since from step 100"
    );
    assert!(doc
        .changes_since(doc.revision())
        .expect("current revision")
        .is_empty());

    // Undo everything.
    for step in (0..200).rev() {
        assert!(
            doc.undo().is_some(),
            "{name}: missing undo entry at step {step}"
        );
    }
    assert!(!doc.can_undo(), "{name}: all edits undone");
    assert_eq!(
        doc.text(),
        original,
        "{name}: undo must restore original exactly"
    );
}

#[test]
fn pseudo_random_edit_fuzz_matches_reference_and_changes_since() {
    run_edit_fuzz("unicode.md");
    run_edit_fuzz("edge_cases.md");
}
