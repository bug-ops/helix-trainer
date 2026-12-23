//! Indent of the line `o`, `O` and Enter create, by a per-language rule that
//! needs no syntax tree.
//!
//! `hx` derives this indent from tree-sitter queries. The rule here
//! approximates them with a bracket scan over the document and a few
//! per-language line patterns; see the helix-core readiness spec (3.8.4) for
//! the cases it still does not match.

pub(crate) mod lexer;
mod statement;

use super::indent::IndentUnit;
use super::language::{LanguageRules, NewlineRules};
use helix_core::Rope;
use helix_core::line_ending::line_end_char_index;
use lexer::{Kind, Lexed};

/// Whether a line opened above a comment line continues that comment
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CommentContinuation {
    /// `O`: the new line starts with the comment token
    Continue,
    /// A change of whole lines: the new line takes plain indentation
    Skip,
}

/// What a new line starts with: its indent and, when it continues a comment,
/// the comment token
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NewLineStart {
    pub indent: String,
    pub comment_token: Option<&'static str>,
}

impl NewLineStart {
    fn plain(indent: String) -> Self {
        Self {
            indent,
            comment_token: None,
        }
    }

    /// Text the new line starts with: the indent, then `token ` when the line
    /// continues a comment
    pub(crate) fn text(&self) -> String {
        match self.comment_token {
            Some(token) => format!("{}{token} ", self.indent),
            None => self.indent.clone(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Paren,
    Brace,
    Square,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Open,
    Close,
}

/// A bracket outside strings and comments, at a document position
struct Bracket {
    line: usize,
    col: usize,
    shape: Shape,
    side: Side,
}

fn classify(ch: char) -> Option<(Shape, Side)> {
    match ch {
        '(' => Some((Shape::Paren, Side::Open)),
        ')' => Some((Shape::Paren, Side::Close)),
        '{' => Some((Shape::Brace, Side::Open)),
        '}' => Some((Shape::Brace, Side::Close)),
        '[' => Some((Shape::Square, Side::Open)),
        ']' => Some((Shape::Square, Side::Close)),
        _ => None,
    }
}

/// Whether `next` starts with a token that carries on the expression after a
/// `.`, as the syntax tree of `hx` reads it; a plain string or char literal
/// does not
fn continues_expression(next: &[char]) -> bool {
    match next {
        ['(' | '&' | '*' | '!' | '-' | '|' | '<' | '.', ..] | [':', ':', ..] => true,
        [first, ..] => first.is_alphanumeric() || *first == '_',
        [] => false,
    }
}

/// The identifier-like word `text` starts with after leading blanks
fn first_word(text: &str) -> String {
    text.trim_start()
        .chars()
        .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
        .collect()
}

/// The words a Rust item can start with
const ITEM_KEYWORDS: &[&str] = &[
    "async",
    "const",
    "enum",
    "extern",
    "fn",
    "impl",
    "macro_rules",
    "mod",
    "pub",
    "static",
    "struct",
    "trait",
    "type",
    "union",
    "unsafe",
    "use",
];

/// The run of spaces and tabs at the start of `line`
pub(crate) fn leading_whitespace(doc: &Rope, line: usize) -> String {
    doc.line(line)
        .chars()
        .take_while(|ch| matches!(ch, ' ' | '\t'))
        .collect()
}

/// Indent rule for one document and language
pub(crate) struct NewlineIndent<'a> {
    pub doc: &'a Rope,
    pub language: &'a LanguageRules,
    pub unit: IndentUnit,
}

impl NewlineIndent<'_> {
    fn line_text(&self, line: usize) -> String {
        self.doc
            .line(line)
            .to_string()
            .trim_end_matches(['\n', '\r'])
            .to_string()
    }

    fn leading_whitespace(&self, line: usize) -> String {
        leading_whitespace(self.doc, line)
    }

    /// Start of the line `o` opens below `line`; `text_end` is the char index
    /// where the line's text ends for this purpose (the cursor for Enter)
    pub(crate) fn below(&self, line: usize, text_end: usize) -> NewLineStart {
        let text = self.line_text(line);
        let own_indent = self.leading_whitespace(line);
        let cut = text_end.saturating_sub(self.doc.line_to_char(line));
        let prefix: String = text.chars().take(cut).collect();

        if let Some(token) = self.language.leading_comment_token(&text) {
            return NewLineStart {
                indent: own_indent,
                comment_token: Some(token),
            };
        }
        let Some(rules) = &self.language.newline else {
            return NewLineStart::plain(own_indent);
        };
        if prefix.trim().is_empty() {
            return NewLineStart::plain(self.indent_below_blank(line, own_indent));
        }
        NewLineStart::plain(self.code_indent(line, cut, rules))
    }

    /// A blank line takes the indent `o` gives below the nearest non-blank
    /// line above it
    fn indent_below_blank(&self, line: usize, own_indent: String) -> String {
        (0..line)
            .rev()
            .find(|&above| !self.line_text(above).trim().is_empty())
            .map_or(own_indent, |above| {
                let end = line_end_char_index(&self.doc.slice(..), above);
                self.below(above, end).indent
            })
    }

    fn code_indent(&self, line: usize, cut: usize, rules: &NewlineRules) -> String {
        let lexed = Lexed::new(self.doc, self.language, rules);
        let (opens_bracket, base_line) = Self::bracket_state(&lexed, line, cut);
        let last_code = lexed
            .last_code_char(line, cut)
            .filter(|&(_, _, kind)| kind == Kind::Code);
        let opens_by_ending = last_code.is_some_and(|(col, last, _)| {
            rules.trailing_openers.contains(&last) && self.starts_block(&lexed, line, col, rules)
        });
        // An opener right before a closer of another shape (`x(]`) is still split
        // onto its own line, as Enter between a pair is.
        let before_closer = last_code
            .is_some_and(|(_, last, _)| matches!(classify(last), Some((_, Side::Open))))
            && self
                .line_text(line)
                .chars()
                .nth(cut)
                .and_then(classify)
                .is_some_and(|(_, side)| side == Side::Close);

        let opens_chain = rules.dot_chains
            && last_code.is_some_and(|(col, _, _)| lexed.is_field_dot(line, col))
            && continues_expression(lexed.code_text_from(line, cut))
            && !lexed.continues_chain(base_line);

        let base = self.leading_whitespace(base_line);
        if opens_bracket || opens_by_ending || before_closer || opens_chain {
            return format!("{base}{}", self.unit);
        }
        let base_text = self.line_text(base_line);
        let first_word = first_word(&base_text);
        if !lexed.has_comment(base_line) && rules.dedent_words.contains(&first_word.as_str()) {
            return self.dedent(&base);
        }
        base
    }

    /// Whether a trailing opener at `(line, col)` starts a block: the line
    /// begins with a compound-statement keyword and the opener is outside
    /// every bracket (so `lambda:`, dict and slice colons do not open)
    fn starts_block(&self, lexed: &Lexed, line: usize, col: usize, rules: &NewlineRules) -> bool {
        let text = self.line_text(line);
        rules.block_keywords.contains(&first_word(&text).as_str())
            && Self::bracket_depth(lexed, line, col) == 0
    }

    /// Number of brackets still open just before `(line, col)`
    fn bracket_depth(lexed: &Lexed, line: usize, col: usize) -> usize {
        Self::open_brackets(lexed, line, col).len()
    }

    /// The brackets still open just before `(line, col)`, outermost first, with
    /// the line of each
    fn open_brackets(lexed: &Lexed, line: usize, col: usize) -> Vec<(Shape, usize)> {
        let split = lexed
            .brackets
            .partition_point(|b| (b.line, b.col) < (line, col));
        let mut stack: Vec<(Shape, usize)> = Vec::new();
        for bracket in &lexed.brackets[..split] {
            match bracket.side {
                Side::Open => stack.push((bracket.shape, bracket.line)),
                Side::Close => {
                    if stack
                        .last()
                        .is_some_and(|&(shape, _)| shape == bracket.shape)
                    {
                        stack.pop();
                    }
                }
            }
        }
        stack
    }

    /// Whether the text before `(line, cut)` leaves a bracket opened on this
    /// line that the rest of the document closes, and the line whose indent
    /// the new line is relative to (the opener's line when this line closes a
    /// bracket opened above)
    fn bracket_state(lexed: &Lexed, line: usize, cut: usize) -> (bool, usize) {
        let brackets = &lexed.brackets;
        let split = brackets.partition_point(|b| (b.line, b.col) < (line, cut));
        let mut stack: Vec<(Shape, usize)> = Vec::new();
        let mut base_line = line;
        for bracket in &brackets[..split] {
            match bracket.side {
                Side::Open => stack.push((bracket.shape, bracket.line)),
                Side::Close => {
                    if let Some(&(_, opened)) = stack.last().filter(|(s, _)| *s == bracket.shape) {
                        stack.pop();
                        if bracket.line == line && opened < line {
                            base_line = opened;
                        }
                    }
                }
            }
        }
        let opened_here = stack.last().is_some_and(|&(_, opened)| opened == line);
        if !opened_here {
            return (false, base_line);
        }
        let depth = stack.len();
        for bracket in &brackets[split..] {
            match bracket.side {
                Side::Open => stack.push((bracket.shape, bracket.line)),
                Side::Close => {
                    if stack.last().is_some_and(|(s, _)| *s == bracket.shape) {
                        stack.pop();
                    }
                }
            }
            if stack.len() < depth {
                return (true, base_line);
            }
        }
        (false, base_line)
    }

    /// Where `Tab` after text sends a cursor at char index `pos`: in a `let`,
    /// `use` or expression statement on one line, where [`statement`] says;
    /// else just after the closer of the innermost bracket pair around it or,
    /// with none, after the closing brace of the first block opened later on
    /// its line (outside every bracket). Outside every bracket, a cursor inside
    /// a first word that starts no item goes to the end of that word. `None`
    /// when the language has no rule or nothing closes.
    pub(crate) fn bracket_closer_after(&self, pos: usize) -> Option<usize> {
        let rules = self.language.newline.as_ref()?;
        let lexed = Lexed::new(self.doc, self.language, rules);
        let line = self.doc.char_to_line(pos);
        let col = pos - self.doc.line_to_char(line);
        let enclosed = Self::bracket_depth(&lexed, line, col) > 0;
        if let Some(end) = self.statement_tab_target(&lexed, line, col) {
            return Some(self.doc.line_to_char(line) + end);
        }
        // `hx` reads such a word as a node of its own, not as the start of the block.
        if !enclosed && let Some(end) = self.plain_first_word_end(line, col) {
            return Some(self.doc.line_to_char(line) + end);
        }
        let split = lexed
            .brackets
            .partition_point(|b| (b.line, b.col) < (line, col));
        let mut depth = 0usize;
        let mut block_depth = None;
        for bracket in &lexed.brackets[split..] {
            match bracket.side {
                Side::Open => {
                    if !enclosed
                        && block_depth.is_none()
                        && depth == 0
                        && bracket.line == line
                        && bracket.shape == Shape::Brace
                    {
                        block_depth = Some(depth);
                    }
                    depth += 1;
                }
                Side::Close => {
                    let closes_target = if enclosed {
                        depth == 0
                    } else {
                        block_depth.is_some_and(|start| depth == start + 1)
                    };
                    if closes_target {
                        return Some(self.doc.line_to_char(bracket.line) + bracket.col + 1);
                    }
                    depth = depth.saturating_sub(1);
                }
            }
        }
        None
    }

    /// The column of [`statement::tab_target`] for the cursor at `(line,
    /// col)`, when the statement there starts and ends on `line`
    fn statement_tab_target(&self, lexed: &Lexed, line: usize, col: usize) -> Option<usize> {
        let innermost = Self::open_brackets(lexed, line, col).pop();
        if innermost.is_some_and(|(shape, opened)| shape != Shape::Brace || opened == line) {
            return None;
        }
        let pos = self.doc.line_to_char(line) + col;
        if lexed
            .spans()
            .iter()
            .any(|span| span.kind != Kind::Code && span.start < pos && pos < span.end)
        {
            return None;
        }
        let continues = (0..line)
            .rev()
            .map(|above| self.code_of(lexed, above))
            .find_map(|code| code.iter().rfind(|ch| !ch.is_whitespace()).copied())
            // In a block a `,` ends an item of a list, not half of a statement.
            .is_some_and(|last| {
                !matches!(last, ';' | '{' | '}' | ']') && (last != ',' || innermost.is_none())
            });
        if continues {
            return None;
        }
        statement::tab_target(&self.code_of(lexed, line), col, innermost.is_some())
    }

    /// The text of `line` with comments blanked and every char of a literal
    /// read as a quote
    fn code_of(&self, lexed: &Lexed, line: usize) -> Vec<char> {
        let start = self.doc.line_to_char(line);
        let spans = lexed.spans();
        let mut next = spans.partition_point(|span| span.end <= start);
        self.line_text(line)
            .chars()
            .enumerate()
            .map(|(col, ch)| {
                let pos = start + col;
                while spans.get(next).is_some_and(|span| span.end <= pos) {
                    next += 1;
                }
                match spans.get(next).filter(|span| span.start <= pos) {
                    Some(span) if span.kind == Kind::Comment => ' ',
                    Some(span) if span.kind == Kind::Str => '"',
                    _ => ch,
                }
            })
            .collect()
    }

    /// The column past the first word of `line`, when `col` is inside that word
    /// and the word starts no Rust item
    fn plain_first_word_end(&self, line: usize, col: usize) -> Option<usize> {
        let text = self.line_text(line);
        let indent = text.chars().take_while(|ch| ch.is_whitespace()).count();
        let word = first_word(&text);
        let end = indent + word.chars().count();
        (indent < col && col < end && !ITEM_KEYWORDS.contains(&word.as_str())).then_some(end)
    }

    /// `indent` minus one unit (as much of it as exists)
    fn dedent(&self, indent: &str) -> String {
        match self.unit {
            IndentUnit::Tab => indent.strip_prefix('\t').unwrap_or(indent).to_string(),
            IndentUnit::Spaces(width) => {
                let spaces = indent.chars().take_while(|ch| *ch == ' ').count();
                let keep = spaces.saturating_sub(usize::from(width.get()));
                format!("{}{}", " ".repeat(keep), &indent[spaces..])
            }
        }
    }

    /// Start of the line `O` opens above `line`
    ///
    /// With [`CommentContinuation::Continue`] a comment line continues its
    /// comment; otherwise the new line takes what `o` would give below the
    /// previous line (the line's own indent for the first line and for
    /// languages without a rule).
    pub(crate) fn above(&self, line: usize, comments: CommentContinuation) -> NewLineStart {
        let own_indent = self.leading_whitespace(line);
        if comments == CommentContinuation::Continue
            && let Some(token) = self.language.leading_comment_token(&self.line_text(line))
        {
            return NewLineStart {
                indent: own_indent,
                comment_token: Some(token),
            };
        }
        match line.checked_sub(1) {
            Some(previous) if self.language.newline.is_some() => {
                let end = line_end_char_index(&self.doc.slice(..), previous);
                NewLineStart::plain(self.below(previous, end).indent)
            }
            _ => NewLineStart::plain(own_indent),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::Language;
    use crate::helix::indent::FOUR_SPACES;

    fn below(language: Language, text: &str, line: usize) -> String {
        let doc = Rope::from_str(text);
        let rules = language.rules();
        let rule = NewlineIndent {
            doc: &doc,
            language: rules,
            unit: FOUR_SPACES,
        };
        let end = line_end_char_index(&doc.slice(..), line);
        rule.below(line, end).text()
    }

    #[test]
    fn brackets_inside_strings_and_comments_do_not_open() {
        assert_eq!(below(Language::Rs, "x(\"(\");\n", 0), "");
        assert_eq!(below(Language::Rs, "x = '(';\n", 0), "");
        assert_eq!(below(Language::Rs, "x(1); // f(\n", 0), "");
        assert_eq!(below(Language::Rs, "fn f<'a>(x: &'a u8) {\n}\n", 0), "    ");
    }

    #[test]
    fn dedent_keeps_what_is_left_of_a_short_indent() {
        let doc = Rope::from_str("");
        let rule = NewlineIndent {
            doc: &doc,
            language: &LanguageRules::PLAIN,
            unit: FOUR_SPACES,
        };
        assert_eq!(rule.dedent("        "), "    ");
        assert_eq!(rule.dedent("  "), "");
        assert_eq!(rule.dedent(""), "");
    }

    fn above(language: Language, text: &str, line: usize) -> NewLineStart {
        let doc = Rope::from_str(text);
        let rule = NewlineIndent {
            doc: &doc,
            language: language.rules(),
            unit: FOUR_SPACES,
        };
        rule.above(line, CommentContinuation::Continue)
    }

    #[test]
    fn above_uses_the_previous_line_or_continues_a_comment() {
        let text = "fn f() {\n    a;\n    // c\n}\n";
        assert_eq!(above(Language::Rs, text, 1).text(), "    ");
        assert_eq!(above(Language::Rs, text, 0).text(), "");
        assert_eq!(above(Language::Rs, text, 2).text(), "    // ");
        assert_eq!(above(Language::Rs, text, 3).text(), "    ");
        assert_eq!(above(Language::Md, "  a\n b\n", 1).text(), " ");
    }

    #[test]
    fn crlf_line_endings_do_not_change_the_rule() {
        assert_eq!(below(Language::Rs, "fn f() {\r\n}\r\n", 0), "    ");
        assert_eq!(below(Language::Rs, "// c\r\n", 0), "// ");
        assert_eq!(below(Language::Py, "if a:\r\n", 0), "    ");
        assert_eq!(below(Language::Rs, "\tx;\r\n", 0), "\t");
    }

    #[test]
    fn tabs_extend_by_the_unit_and_dedent_removes_one_tab() {
        let doc = Rope::from_str("");
        let rule = NewlineIndent {
            doc: &doc,
            language: &LanguageRules::PLAIN,
            unit: IndentUnit::Tab,
        };
        assert_eq!(rule.dedent("\t\t"), "\t");
        assert_eq!(rule.dedent(""), "");
    }

    proptest::proptest! {
        #[test]
        fn rule_never_panics_on_arbitrary_text(
            text in "[ \\t\\r\\n(){}\\[\\]\"'a1./#:\\\\]{0,60}",
            line in 0usize..8,
            language in proptest::sample::select(vec![Language::Rs, Language::Py, Language::Md]),
        ) {
            let doc = Rope::from_str(&text);
            let line = line.min(doc.len_lines() - 1);
            let rules = language.rules();
            let rule = NewlineIndent { doc: &doc, language: rules, unit: FOUR_SPACES };
            let end = line_end_char_index(&doc.slice(..), line);
            let _ = rule.below(line, end);
            let _ = rule.below(line, doc.line_to_char(line));
            let _ = rule.above(line, CommentContinuation::Continue);
            if let Some(newline) = &rules.newline {
                let lexed = Lexed::new(&doc, rules, newline);
                let _ = NewlineIndent::bracket_state(&lexed, line, 0);
                let _ = NewlineIndent::bracket_state(&lexed, line, usize::MAX / 2);
                let _ = lexed.last_code_char(line, usize::MAX);
                let _ = lexed.continues_chain(line);
                let _ = lexed.code_text_from(line, usize::MAX);
            }
        }
    }

    #[test]
    fn closing_line_is_relative_to_the_line_that_opened_the_bracket() {
        let text = "fn f() {\n    let a = foo(1,\n        2);\n}\n";
        assert_eq!(below(Language::Rs, text, 2), "    ");
    }

    fn statement_target(text: &str, line: usize, col: usize) -> Option<usize> {
        let doc = Rope::from_str(text);
        let language = Language::Rs.rules();
        let rules = language.newline.as_ref().expect("Rust has newline rules");
        let rule = NewlineIndent {
            doc: &doc,
            language,
            unit: FOUR_SPACES,
        };
        rule.statement_tab_target(&Lexed::new(&doc, language, rules), line, col)
    }

    #[test]
    fn statement_tab_rule_leaves_literals_and_comments_alone() {
        assert_eq!(statement_target("let s = ab + cd;\n", 0, 13), Some(15));
        assert_eq!(statement_target("let s = \"ab cd\";\n", 0, 13), None);
        assert_eq!(statement_target("let s = /* ab cd */ e;\n", 0, 14), None);
    }

    #[test]
    fn statement_tab_rule_skips_a_line_continuing_a_statement() {
        assert_eq!(statement_target("f();\n    bb;\n", 1, 5), Some(6));
        assert_eq!(statement_target("let x = a\n    + bb;\n", 1, 7), None);
    }

    #[test]
    fn statement_tab_rule_skips_brackets_that_are_not_an_earlier_block() {
        assert_eq!(statement_target("fn f() {\n    bb;\n}\n", 1, 5), Some(6));
        assert_eq!(statement_target("let v = [a, b];\n", 0, 10), None);
        assert_eq!(statement_target("if a { bb; }\n", 0, 8), None);
    }
}
