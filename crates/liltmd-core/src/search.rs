//! Search and replace over document text with literal, whole-word and regex
//! modes. Results are byte ranges into the UTF-8 document text.

use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::transaction::{TextEdit, Transaction};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub pattern: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

impl SearchQuery {
    pub fn is_empty(&self) -> bool {
        self.pattern.is_empty()
    }
}

fn build_regex(query: &SearchQuery) -> Result<Option<Regex>, String> {
    if query.pattern.is_empty() {
        return Ok(None);
    }
    let body = if query.regex {
        query.pattern.clone()
    } else {
        regex::escape(&query.pattern)
    };
    let body = if query.whole_word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    RegexBuilder::new(&body)
        .case_insensitive(!query.case_sensitive)
        .build()
        .map(Some)
        .map_err(|e| friendly_regex_error(&e))
}

fn friendly_regex_error(err: &regex::Error) -> String {
    let text = err.to_string();
    // Strip the multi-line debug wrapper regex-syntax adds; keep the message.
    let compact: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('^') && !l.starts_with('|'))
        .collect();
    if compact.is_empty() {
        "Invalid regular expression".to_string()
    } else {
        compact.join(" ")
    }
}

/// Find all non-overlapping matches of `query` in `text`.
pub fn find_matches(text: &str, query: &SearchQuery) -> Result<Vec<Range<usize>>, String> {
    let Some(re) = build_regex(query)? else {
        return Ok(Vec::new());
    };
    Ok(re
        .find_iter(text)
        .filter(|m| m.end() > m.start())
        .map(|m| m.start()..m.end())
        .collect())
}

/// Compute the replacement text for a single match.
pub fn replacement_for(
    text: &str,
    range: &Range<usize>,
    query: &SearchQuery,
    replacement: &str,
) -> String {
    if query.regex {
        if let Ok(Some(re)) = build_regex(query) {
            if let Some(caps) = re.captures(&text[range.clone()]) {
                let mut out = String::new();
                caps.expand(replacement, &mut out);
                return out;
            }
        }
    }
    replacement.to_string()
}

/// Build a transaction replacing every match of `query`. Returns `Ok(None)`
/// when nothing would change.
pub fn replace_all(
    text: &str,
    query: &SearchQuery,
    replacement: &str,
) -> Result<Option<Transaction>, String> {
    let matches = find_matches(text, query)?;
    if matches.is_empty() {
        return Ok(None);
    }
    let re = build_regex(query)?;
    let mut edits = Vec::new();
    for range in matches {
        let new_text = match &re {
            Some(re) if query.regex => {
                let mut out = String::new();
                if let Some(caps) = re.captures(&text[range.clone()]) {
                    caps.expand(replacement, &mut out);
                }
                out
            }
            _ => replacement.to_string(),
        };
        if text[range.clone()] != new_text {
            edits.push(TextEdit::replace(range.start, range.end, new_text));
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    Ok(Some(Transaction::new("Replace all").edits(edits)))
}

/// Next match index after `cursor` (wrapping around) for incremental search.
pub fn next_match(matches: &[Range<usize>], cursor: usize) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let idx = matches.partition_point(|m| m.start <= cursor);
    Some(if idx >= matches.len() { 0 } else { idx })
}

/// Previous match index before `cursor` (wrapping around).
pub fn prev_match(matches: &[Range<usize>], cursor: usize) -> Option<usize> {
    if matches.is_empty() {
        return None;
    }
    let idx = matches.partition_point(|m| m.start < cursor);
    Some(if idx == 0 { matches.len() - 1 } else { idx - 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(pattern: &str) -> SearchQuery {
        SearchQuery {
            pattern: pattern.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn literal_search_is_case_insensitive_by_default() {
        let text = "Rust and rust and RUST";
        let matches = find_matches(text, &q("rust")).unwrap();
        assert_eq!(matches.len(), 3);
        let q2 = SearchQuery {
            case_sensitive: true,
            ..q("rust")
        };
        assert_eq!(find_matches(text, &q2).unwrap(), vec![9..13]);
    }

    #[test]
    fn whole_word_search() {
        let text = "rust rusty rust";
        let query = SearchQuery {
            whole_word: true,
            ..q("rust")
        };
        assert_eq!(find_matches(text, &query).unwrap(), vec![0..4, 11..15]);
    }

    #[test]
    fn regex_search_and_replacement_groups() {
        let text = "foo123 bar45";
        let query = SearchQuery {
            pattern: r"([a-z]+)(\d+)".into(),
            regex: true,
            ..Default::default()
        };
        let matches = find_matches(text, &query).unwrap();
        assert_eq!(matches, vec![0..6, 7..12]);
        let tx = replace_all(text, &query, "$2-$1").unwrap().unwrap();
        assert_eq!(tx.apply_to_string(text), "123-foo 45-bar");
    }

    #[test]
    fn literal_replace_all_preserves_rest() {
        let text = "a cat and a cat\n";
        let query = q("cat");
        let tx = replace_all(text, &query, "dog").unwrap().unwrap();
        assert_eq!(tx.apply_to_string(text), "a dog and a dog\n");
    }

    #[test]
    fn unicode_and_multibyte_offsets() {
        let text = "héllo wörld héllo";
        let query = q("héllo");
        let matches = find_matches(text, &query).unwrap();
        assert_eq!(matches.len(), 2);
        assert_eq!(&text[matches[0].clone()], "héllo");
        let tx = replace_all(text, &query, "hi").unwrap().unwrap();
        assert_eq!(tx.apply_to_string(text), "hi wörld hi");
    }

    #[test]
    fn invalid_regex_reports_error() {
        let query = SearchQuery {
            pattern: "(".into(),
            regex: true,
            ..Default::default()
        };
        assert!(find_matches("text", &query).is_err());
    }

    #[test]
    fn empty_pattern_matches_nothing() {
        assert!(find_matches("text", &q("")).unwrap().is_empty());
        assert!(replace_all("text", &q(""), "x").unwrap().is_none());
    }

    #[test]
    fn next_and_prev_wrap() {
        let matches = vec![2..4, 8..10];
        assert_eq!(next_match(&matches, 0), Some(0));
        assert_eq!(next_match(&matches, 2), Some(1));
        assert_eq!(next_match(&matches, 9), Some(0));
        assert_eq!(prev_match(&matches, 8), Some(0));
        assert_eq!(prev_match(&matches, 10), Some(1));
        assert_eq!(prev_match(&matches, 2), Some(1));
        assert_eq!(prev_match(&matches, 0), Some(1));
    }

    #[test]
    fn zero_width_matches_are_skipped() {
        let query = SearchQuery {
            pattern: "a*".into(),
            regex: true,
            ..Default::default()
        };
        let matches = find_matches("baaac", &query).unwrap();
        assert_eq!(matches, vec![1..4]);
    }
}
