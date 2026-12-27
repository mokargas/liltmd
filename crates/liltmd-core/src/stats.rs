//! Lightweight document statistics for the status bar.

/// Document statistics shown in the status bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DocStats {
    pub words: usize,
    pub chars: usize,
    pub lines: usize,
    pub reading_minutes: usize,
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x2FA1F)
}

/// Count words (whitespace-separated, with CJK characters counted
/// individually), characters, lines and estimated reading time.
pub fn doc_stats(text: &str) -> DocStats {
    let mut words = 0usize;
    let mut in_word = false;
    let mut chars = 0usize;
    let mut lines = if text.is_empty() { 0 } else { 1 };
    for c in text.chars() {
        chars += 1;
        if c == '\n' {
            lines += 1;
        }
        if c.is_whitespace() {
            in_word = false;
        } else if is_cjk(c) {
            words += 1;
            in_word = false;
        } else if !in_word {
            words += 1;
            in_word = true;
        }
    }
    let reading_minutes = if words == 0 { 0 } else { words.div_ceil(200) };
    DocStats {
        words,
        chars,
        lines,
        reading_minutes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_words_chars_lines() {
        let stats = doc_stats("Hello world\nsecond line\n");
        assert_eq!(stats.words, 4);
        assert_eq!(stats.lines, 3);
        assert_eq!(stats.chars, 24);
        assert_eq!(stats.reading_minutes, 1);
    }

    #[test]
    fn empty_document() {
        let stats = doc_stats("");
        assert_eq!(stats, DocStats::default());
    }

    #[test]
    fn counts_cjk_characters_as_words() {
        let stats = doc_stats("你好 world");
        assert_eq!(stats.words, 3);
    }
}
