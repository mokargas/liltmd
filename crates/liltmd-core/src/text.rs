//! Small UTF-8 aware helpers shared across the engine.
//!
//! All public offsets in `liltmd-core` are **byte offsets** into the UTF-8
//! document text, always on character boundaries.

/// Round `offset` down to the nearest UTF-8 character boundary.
pub fn floor_char_boundary(text: &str, mut offset: usize) -> usize {
    if offset >= text.len() {
        return text.len();
    }
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

/// Round `offset` up to the nearest UTF-8 character boundary.
pub fn ceil_char_boundary(text: &str, mut offset: usize) -> usize {
    if offset >= text.len() {
        return text.len();
    }
    while offset < text.len() && !text.is_char_boundary(offset) {
        offset += 1;
    }
    offset
}

/// Start byte offset of every line in `text`. Always contains at least `0`.
pub fn line_starts(text: &str) -> Vec<usize> {
    let mut starts = vec![0usize];
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            starts.push(i + 1);
        }
    }
    starts
}

/// 0-based line index containing `offset`.
pub fn line_of_offset(starts: &[usize], offset: usize) -> usize {
    match starts.binary_search(&offset) {
        Ok(line) => line,
        Err(next) => next.saturating_sub(1),
    }
}

/// Content range of line `line` (0-based), excluding the trailing newline
/// (both `\n` and `\r\n`).
pub fn line_content_range(text: &str, starts: &[usize], line: usize) -> std::ops::Range<usize> {
    if line >= starts.len() {
        let len = text.len();
        return len..len;
    }
    let start = starts[line];
    let end = if line + 1 < starts.len() {
        starts[line + 1]
    } else {
        text.len()
    };
    let mut content_end = end;
    if content_end > start && text.as_bytes()[content_end - 1] == b'\n' {
        content_end -= 1;
    }
    if content_end > start && text.as_bytes()[content_end - 1] == b'\r' {
        content_end -= 1;
    }
    start..content_end
}

/// Detect the dominant line ending style of a text.
pub fn detect_eol(text: &str) -> &'static str {
    let mut crlf = 0usize;
    let mut lf = 0usize;
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b'\n' {
            if i > 0 && bytes[i - 1] == b'\r' {
                crlf += 1;
            } else {
                lf += 1;
            }
        }
    }
    if crlf > lf {
        "\r\n"
    } else {
        "\n"
    }
}

/// Number of Unicode scalar values (not grapheme clusters) in `s`.
pub fn char_count(s: &str) -> usize {
    s.chars().count()
}

/// Stable 64-bit FNV-1a hash used for content stamps.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Clamp a byte offset to a valid character boundary inside `text`.
pub fn clamp_offset(text: &str, offset: usize) -> usize {
    floor_char_boundary(text, offset.min(text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_helpers_handle_crlf_and_no_final_newline() {
        let text = "alpha\r\nbeta\ngamma";
        let starts = line_starts(text);
        assert_eq!(starts, vec![0, 7, 12]);
        assert_eq!(&text[line_content_range(text, &starts, 0)], "alpha");
        assert_eq!(&text[line_content_range(text, &starts, 1)], "beta");
        assert_eq!(&text[line_content_range(text, &starts, 2)], "gamma");
        assert_eq!(line_of_offset(&starts, 7), 1);
        assert_eq!(line_of_offset(&starts, 8), 1);
    }

    #[test]
    fn char_boundary_helpers_round_safely() {
        let text = "aé😀b";
        // 'é' occupies bytes 1..3, '😀' occupies 3..7
        assert_eq!(floor_char_boundary(text, 2), 1);
        assert_eq!(ceil_char_boundary(text, 2), 3);
        assert_eq!(floor_char_boundary(text, 5), 3);
        assert_eq!(ceil_char_boundary(text, 5), 7);
        assert_eq!(floor_char_boundary(text, 99), text.len());
    }

    #[test]
    fn detects_dominant_eol() {
        assert_eq!(detect_eol("a\r\nb\r\nc\n"), "\r\n");
        assert_eq!(detect_eol("a\nb\n"), "\n");
        assert_eq!(detect_eol("no newline"), "\n");
    }
}
