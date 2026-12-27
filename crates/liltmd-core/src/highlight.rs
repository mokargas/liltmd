//! Syntax highlighting for fenced code blocks using `syntect`, mapped onto a
//! small palette-agnostic token vocabulary so the UI can apply its own theme.

use std::sync::OnceLock;

use syntect::parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet};

/// Semantic token categories produced by [`highlight_code`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TokenKind {
    Plain,
    Comment,
    String,
    Keyword,
    Number,
    Function,
    Type,
    Constant,
    Variable,
    Operator,
    Punctuation,
    Tag,
    Attribute,
    Heading,
}

/// A highlighted run of text within one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenSpan {
    pub text: String,
    pub kind: TokenKind,
}

/// A highlighted line: spans covering the whole line (without its newline).
pub type HighlightedLine = Vec<TokenSpan>;

/// Shared syntax definitions (loaded once, ~1 MB of embedded grammars).
pub fn syntax_set() -> &'static SyntaxSet {
    static SET: OnceLock<SyntaxSet> = OnceLock::new();
    SET.get_or_init(SyntaxSet::load_defaults_newlines)
}

fn aliases(lang: &str) -> &'static [&'static str] {
    match lang.to_ascii_lowercase().as_str() {
        "rs" => &["rust"],
        "py" | "py3" => &["python"],
        "js" | "mjs" | "cjs" => &["javascript", "js"],
        "ts" => &["typescript", "ts"],
        "tsx" => &["typescriptreact", "tsx", "typescript"],
        "jsx" => &["javascriptreact", "jsx", "javascript"],
        "sh" | "zsh" | "shell" => &["bash", "sh"],
        "yml" => &["yaml"],
        "md" | "markdown" => &["markdown"],
        "cpp" | "cxx" | "cc" | "hpp" => &["c++", "cpp"],
        "cs" | "csharp" => &["c#", "cs"],
        "kt" | "kts" => &["kotlin"],
        "rb" => &["ruby"],
        "toml" => &["toml", "ini"],
        "json" => &["json"],
        "jsonc" => &["json"],
        "html" | "htm" => &["html"],
        "css" => &["css"],
        "scss" => &["scss"],
        "sql" => &["sql"],
        "go" | "golang" => &["go"],
        "java" => &["java"],
        "swift" => &["swift"],
        "dockerfile" | "docker" => &["dockerfile"],
        "diff" | "patch" => &["diff"],
        "xml" => &["xml"],
        "ini" | "cfg" | "conf" => &["ini"],
        "lua" => &["lua"],
        "php" => &["php"],
        "r" => &["r"],
        "dart" => &["dart"],
        "scala" => &["scala"],
        "haskell" | "hs" => &["haskell"],
        "elixir" | "ex" => &["elixir"],
        "zig" => &["zig"],
        "graphql" | "gql" => &["graphql"],
        "vue" => &["vue", "html"],
        "svelte" => &["svelte", "html"],
        "tex" | "latex" => &["latex", "tex"],
        _ => &[],
    }
}

/// Resolve a language token (e.g. `rust`, `rs`, `C++`) to a syntax.
pub fn resolve_language(lang: &str) -> Option<&'static SyntaxReference> {
    let set = syntax_set();
    let trimmed = lang.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(syn) = set.find_syntax_by_token(trimmed) {
        return Some(syn);
    }
    for alias in aliases(trimmed) {
        if let Some(syn) = set.find_syntax_by_token(alias) {
            return Some(syn);
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    set.syntaxes()
        .iter()
        .find(|s| s.name.to_ascii_lowercase() == lower)
}

pub fn language_supported(lang: &str) -> bool {
    resolve_language(lang).is_some()
}

/// Display name for a language token (e.g. `rust` → `Rust`).
pub fn language_display_name(lang: &str) -> String {
    match resolve_language(lang) {
        Some(syn) => syn.name.clone(),
        None => lang.trim().to_string(),
    }
}

fn classify(stack: &ScopeStack) -> TokenKind {
    // Innermost scope wins, but pure punctuation scopes (e.g.
    // `punctuation.definition.comment`) defer to their enclosing construct.
    let mut saw_punctuation = false;
    for scope in stack.as_slice().iter().rev() {
        let s = scope.build_string();
        if s.starts_with("punctuation") {
            saw_punctuation = true;
            continue;
        }
        let kind = classify_one(&s);
        if kind != TokenKind::Plain {
            return kind;
        }
    }
    if saw_punctuation {
        TokenKind::Punctuation
    } else {
        TokenKind::Plain
    }
}

fn classify_one(scope: &str) -> TokenKind {
    if scope.starts_with("comment") {
        return TokenKind::Comment;
    }
    if scope.starts_with("string") || scope.starts_with("constant.character.escape") {
        return TokenKind::String;
    }
    if scope.starts_with("constant.numeric") {
        return TokenKind::Number;
    }
    if scope.starts_with("constant.language") || scope.starts_with("constant.other") {
        return TokenKind::Constant;
    }
    if scope.starts_with("constant") {
        return TokenKind::Constant;
    }
    if scope.starts_with("keyword.operator") {
        return TokenKind::Operator;
    }
    if scope.starts_with("keyword")
        || scope.starts_with("storage.modifier")
        || scope.starts_with("storage.type.function")
    {
        return TokenKind::Keyword;
    }
    if scope.starts_with("storage.type") {
        return TokenKind::Type;
    }
    if scope.starts_with("storage") {
        return TokenKind::Keyword;
    }
    if scope.starts_with("entity.name.function")
        || scope.starts_with("support.function")
        || scope.starts_with("meta.function-call")
    {
        return TokenKind::Function;
    }
    if scope.starts_with("entity.name.type")
        || scope.starts_with("entity.name.class")
        || scope.starts_with("entity.name.struct")
        || scope.starts_with("entity.name.enum")
        || scope.starts_with("entity.name.interface")
        || scope.starts_with("entity.other.inherited-class")
        || scope.starts_with("support.type")
        || scope.starts_with("support.class")
    {
        return TokenKind::Type;
    }
    if scope.starts_with("entity.name.tag") || scope.starts_with("meta.tag") {
        return TokenKind::Tag;
    }
    if scope.starts_with("entity.other.attribute-name") {
        return TokenKind::Attribute;
    }
    if scope.starts_with("variable") || scope.starts_with("support.variable") {
        return TokenKind::Variable;
    }
    if scope.starts_with("markup.heading") {
        return TokenKind::Heading;
    }
    if scope.starts_with("markup.raw") || scope.starts_with("markup.inline") {
        return TokenKind::String;
    }
    if scope.starts_with("markup.inserted") {
        return TokenKind::String;
    }
    if scope.starts_with("markup.deleted") {
        return TokenKind::Constant;
    }
    TokenKind::Plain
}

fn push_span(spans: &mut HighlightedLine, text: &str, kind: TokenKind) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.kind == kind {
            last.text.push_str(text);
            return;
        }
    }
    spans.push(TokenSpan {
        text: text.to_string(),
        kind,
    });
}

/// Highlight `code` for a language token. Returns one entry per display line
/// (no trailing empty line for a trailing newline). Unknown languages return
/// plain lines.
pub fn highlight_code(code: &str, lang: &str) -> Vec<HighlightedLine> {
    let body = code.strip_suffix('\n').unwrap_or(code);
    let mut highlighter = CodeHighlighter::new(lang);
    body.split('\n')
        .map(|line| highlighter.line(line))
        .collect()
}

/// Consume consecutive physical lines of one block, retaining multiline syntax
/// context across batches. Start a new highlighter if the prefix changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeHighlighter {
    state: Option<ParseState>,
    stack: ScopeStack,
}

impl CodeHighlighter {
    pub fn new(lang: &str) -> Self {
        Self {
            state: resolve_language(lang).map(ParseState::new),
            stack: ScopeStack::new(),
        }
    }

    /// `raw_line` excludes the LF. A CR from a CRLF pair is optional.
    pub fn line(&mut self, raw_line: &str) -> HighlightedLine {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let plain = || {
            let mut spans = Vec::new();
            push_span(&mut spans, line, TokenKind::Plain);
            spans
        };
        let Some(state) = &mut self.state else {
            return plain();
        };
        let mut with_nl = String::with_capacity(line.len() + 1);
        with_nl.push_str(line);
        with_nl.push('\n');
        let Ok(ops) = state.parse_line(&with_nl, syntax_set()) else {
            return plain();
        };
        let stack = &mut self.stack;
        let mut spans: HighlightedLine = Vec::new();
        let mut last = 0usize;
        for (idx, op) in ops {
            let idx = idx.min(line.len());
            if idx > last {
                push_span(&mut spans, &line[last..idx], classify(stack));
                last = idx;
            }
            if stack.apply(&op).is_err() {
                // Recover from unbalanced scope ops rather than losing text.
                *stack = ScopeStack::new();
            }
        }
        if last < line.len() {
            push_span(&mut spans, &line[last..], classify(stack));
        }
        spans
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(lines: &[HighlightedLine]) -> Vec<(String, TokenKind)> {
        lines
            .iter()
            .flat_map(|l| l.iter().map(|s| (s.text.clone(), s.kind)))
            .collect()
    }

    #[test]
    fn checkpoints_distinguish_open_comments_from_local_renames() {
        let mut a = CodeHighlighter::new("rust");
        let mut b = a.clone();
        a.line("let foo = 1;");
        b.line("let bar = 1;");
        assert_eq!(a, b);
        b.line("/*");
        assert_ne!(a, b);
    }

    #[test]
    fn resumed_lines_keep_comment_scope_until_the_closing_delimiter() {
        let mut h = CodeHighlighter::new("rust");
        h.line("/* open\r");
        h.line("");
        assert_eq!(h.line("let n = 1;")[0].kind, TokenKind::Comment);
        h.line("*/");
        assert_eq!(h.line("fn next() {}")[0].kind, TokenKind::Keyword);
    }

    #[test]
    fn highlights_rust_keywords_strings_comments() {
        let code = "// note\nfn main() {\n    let x: u32 = 42;\n    println!(\"hi\");\n}\n";
        let lines = highlight_code(code, "rust");
        assert_eq!(lines.len(), 5);
        let tokens = flat(&lines);
        assert!(tokens
            .iter()
            .any(|(t, k)| t == "// note" && *k == TokenKind::Comment));
        assert!(tokens
            .iter()
            .any(|(t, k)| t == "fn" && *k == TokenKind::Keyword));
        assert!(tokens
            .iter()
            .any(|(t, k)| t == "42" && *k == TokenKind::Number));
        assert!(tokens
            .iter()
            .any(|(t, k)| t.contains("hi") && *k == TokenKind::String));
        // Every line's spans reconstruct the original line.
        let body = code.strip_suffix('\n').unwrap();
        for (line, spans) in body.split('\n').zip(lines.iter()) {
            let joined: String = spans.iter().map(|s| s.text.as_str()).collect();
            assert_eq!(joined, line);
        }
    }

    #[test]
    fn aliases_and_names_resolve() {
        assert!(language_supported("rs"));
        assert!(language_supported("py"));
        assert!(language_supported("js"));
        assert!(language_supported("C++"));
        assert!(language_supported("rust"));
        assert!(!language_supported("not-a-language"));
        assert_eq!(language_display_name("rs"), "Rust");
    }

    #[test]
    fn empty_code_and_multiline_strings_do_not_panic() {
        assert_eq!(highlight_code("", "rust").len(), 1);
        let lines = highlight_code("/* start\nstill comment\n*/\ncode", "c");
        assert!(lines.len() == 4);
        let joined: String = flat(&lines).into_iter().map(|(t, _)| t).collect();
        assert_eq!(joined, "/* startstill comment*/code");
    }

    #[test]
    fn python_highlighting() {
        let lines = highlight_code("def hello(name):\n    return f\"hi {name}\"\n", "python");
        let tokens = flat(&lines);
        assert!(tokens
            .iter()
            .any(|(t, k)| t == "def" && *k == TokenKind::Keyword));
        assert!(tokens.iter().any(|(_, k)| *k == TokenKind::String));
    }
}
