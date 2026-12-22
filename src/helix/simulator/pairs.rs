//! The pairs `mm`, `mim`, `mam` and the `m` object of `md`/`mr` look up.
//!
//! `hx` reads them from the syntax tree. This index emulates the common cases
//! with one lexical pass per command: quotes of string literals pair, brackets
//! inside literals and comments are not code, a comment pairs its own brackets
//! and quotes, and Rust generic `<>` are told from operators by spacing. From
//! whitespace in a plain comment only the pair ending its text is found, when
//! the text starts with the same opener. A Rust `//` comment leads on to the
//! code around it once that pair is passed.
//! Explicit-character objects (`md(`, `mi"`) stay plaintext, as in `hx`, and
//! do not use it.

use std::collections::HashMap;
use std::num::NonZeroUsize;

use helix_core::match_brackets::{BRACKETS, find_matching_bracket_plaintext};
use helix_core::{Range, Rope};

use crate::helix::language::{LanguageRules, PairSyntax};
use crate::helix::newline_indent::lexer::{Kind, Lexed, Span};

/// `()`, `{}`, `[]` and `<>`; [`BRACKETS`] continues with the typographic and
/// full-width pairs
const ASCII_BRACKETS: usize = 4;

const PROSE_QUOTES: &[char] = &['"', '\'', '`'];

/// Backticks pair in Markdown, not in a code comment
const COMMENT_QUOTES: &[char] = &['"', '\''];

/// The part of a document a pair belongs to; a pair never crosses it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    Code,
    /// The comment with this index
    Comment(usize),
}

/// Two characters that match, by char index
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pair {
    open: usize,
    close: usize,
    region: Region,
}

/// How `hx` parses a comment, which decides what it finds from whitespace there
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommentKind {
    /// `//` and `#`
    Line,
    /// `/* */`
    Block,
    /// A Rust doc comment, parsed as Markdown, so its pairs also nest
    Doc,
}

/// The part of a comment `hx` parses as comment text
struct Comment {
    text: std::ops::Range<usize>,
    kind: CommentKind,
}

/// Whether a cursor on the closer of a pair is inside that pair
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Closer {
    /// Prose: the pair of the closer under the cursor is selected
    Own,
    /// Code: `hx` searches from the end of the cursor, so the parent pair is
    Parent,
}

/// Every pair of one document, as the closest-pair commands see them
pub(crate) struct PairIndex {
    doc: Rope,
    chars: Vec<char>,
    /// Sorted by opener
    pairs: Vec<Pair>,
    partners: HashMap<usize, usize>,
    /// In document order
    comments: Vec<Comment>,
    syntax: PairSyntax,
}

impl PairIndex {
    /// Read `doc` once, as `language` says which characters pair
    pub(crate) fn new(doc: &Rope, language: &LanguageRules) -> Self {
        let chars: Vec<char> = doc.chars().collect();
        let mut index = Self {
            doc: doc.clone(),
            chars,
            pairs: Vec::new(),
            partners: HashMap::new(),
            comments: Vec::new(),
            syntax: language.pair_syntax,
        };
        match (language.pair_syntax, &language.newline) {
            (PairSyntax::Python | PairSyntax::Rust, Some(rules)) => {
                let lexed = Lexed::new(doc, language, rules);
                index.scan_code(lexed.spans(), rules.string_quotes);
            }
            _ => index.scan_prose(0..index.chars.len(), Region::Code, PROSE_QUOTES),
        }
        index.pairs.sort_unstable_by_key(|pair| pair.open);
        index.partners = index
            .pairs
            .iter()
            .flat_map(|pair| [(pair.open, pair.close), (pair.close, pair.open)])
            .collect();
        index
    }

    /// The `count`th pair around `range`, innermost first, opener first
    pub(crate) fn enclosing(&self, range: Range, count: NonZeroUsize) -> Option<(usize, usize)> {
        // `hx` searches from the position after the range, not its last character.
        let to = range.to();
        let region = match self.region_at(to) {
            // A Python comment that only begins there holds none of the range.
            Region::Comment(index)
                if self.syntax == PairSyntax::Python && self.comments[index].text.start == to =>
            {
                Region::Code
            }
            region => region,
        };
        match region {
            Region::Comment(index)
                if self.syntax == PairSyntax::Rust
                    && self.comments[index].kind == CommentKind::Line =>
            {
                self.enclosing_through_line_comment(index, range, count)
            }
            Region::Comment(index) if self.is_blank(to) => {
                let ending = self.pair_ending_comment(index).filter(|&(open, close)| {
                    count == NonZeroUsize::MIN && open <= range.from() && close + 1 >= to
                });
                match self.comments[index].kind {
                    CommentKind::Line | CommentKind::Block => ending,
                    CommentKind::Doc => ending.or_else(|| self.enclosing_in(region, range, count)),
                }
            }
            region => self.enclosing_in(region, range, count),
        }
    }

    /// `hx` steps outwards from the end of the range, one found pair at a time,
    /// so it reaches the code only past a pair that ends the comment
    fn enclosing_through_line_comment(
        &self,
        index: usize,
        range: Range,
        count: NonZeroUsize,
    ) -> Option<(usize, usize)> {
        let (from, to) = (range.from(), range.to());
        let mut wanted = count.get();
        let mut at = to;
        while self.comments[index].text.contains(&at) {
            let (open, close) = if self.is_blank(at) {
                // `hx` can hang behind that pair, where it never gets past it.
                self.pair_ending_comment(index)
                    .filter(|&(_, close)| close >= at)?
            } else {
                self.around_or_ahead(Region::Comment(index), at)?
            };
            if open <= from && close + 1 >= to {
                wanted -= 1;
                if wanted == 0 {
                    return Some((open, close));
                }
            }
            at = close + 1;
        }
        self.enclosing_in(Region::Code, range, NonZeroUsize::new(wanted)?)
    }

    /// The pair of `region` around `pos`, else the next one that opens after it
    fn around_or_ahead(&self, region: Region, pos: usize) -> Option<(usize, usize)> {
        let here = Range::new(pos, pos + 1);
        self.enclosing_in(region, here, NonZeroUsize::MIN)
            .or_else(|| {
                let ahead = self.pairs.partition_point(|pair| pair.open <= pos);
                self.pairs[ahead..]
                    .iter()
                    .find(|pair| pair.region == region)
                    .map(|pair| (pair.open, pair.close))
            })
    }

    fn is_blank(&self, pos: usize) -> bool {
        self.chars.get(pos).is_some_and(|ch| ch.is_whitespace())
    }

    /// The pair `hx` finds from whitespace in comment `index`, where it sees
    /// the whole comment as one node: the one closing on the last character of
    /// the text, if the first character is the same opener
    fn pair_ending_comment(&self, index: usize) -> Option<(usize, usize)> {
        let text = self.comments[index].text.clone();
        let chars = &self.chars[text.clone()];
        let first = text.start + chars.iter().position(|ch| !ch.is_whitespace())?;
        let close = text.start + chars.iter().rposition(|ch| !ch.is_whitespace())?;
        let open = match self.partners.get(&close) {
            Some(&partner) if partner < close => {
                (self.chars[partner] == self.chars[first]).then_some(partner)
            }
            // `hx` matches a bracket closer left without a partner with the first character.
            _ => {
                let ends = (self.chars[first], self.chars[close]);
                BRACKETS[..ASCII_BRACKETS].contains(&ends).then_some(first)
            }
        }?;
        Some((open, close))
    }

    /// The `count`th pair of `region` around `range`
    fn enclosing_in(
        &self,
        region: Region,
        range: Range,
        count: NonZeroUsize,
    ) -> Option<(usize, usize)> {
        let (from, to) = (range.from(), range.to());
        let closer = match (self.syntax, region) {
            (PairSyntax::Prose, _) | (_, Region::Comment(_)) => Closer::Own,
            (PairSyntax::Python | PairSyntax::Rust, Region::Code) => Closer::Parent,
        };
        let opened = self.pairs.partition_point(|pair| pair.open <= from);
        self.pairs[..opened]
            .iter()
            .rev()
            .filter(|pair| {
                let end = match closer {
                    Closer::Own => pair.close + 1,
                    Closer::Parent => pair.close,
                };
                pair.region == region && end >= to
            })
            .nth(count.get() - 1)
            .map(|pair| (pair.open, pair.close))
    }

    /// Where `mm` sends a cursor at `pos`: the partner of the character under
    /// it, else in Rust the `]` of the index the name under it starts, else the
    /// closer of the enclosing pair
    pub(crate) fn matching(&self, pos: usize) -> Option<usize> {
        self.partners
            .get(&pos)
            .copied()
            .or_else(|| self.text_partner(pos))
            .or_else(|| self.indexed_closer(pos))
            .or_else(|| self.closer_around(pos))
    }

    /// The closer `mm` goes to from a cursor on neither a bracket nor a quote
    fn closer_around(&self, pos: usize) -> Option<usize> {
        let region = self.region_at(pos);
        // `mm` searches from the cursor itself.
        let nested = || self.enclosing_in(region, Range::new(pos, pos + 1), NonZeroUsize::MIN);
        let pair = match region {
            Region::Comment(index) if self.is_blank(pos) => {
                let ending = self.pair_ending_comment(index);
                // Only `//` comments use it from outside: `hx` can hang there on delimited ones.
                let around = ending.filter(|&(open, close)| (open..close).contains(&pos));
                match self.comments[index].kind {
                    CommentKind::Line => ending,
                    CommentKind::Block => around,
                    CommentKind::Doc => around.or_else(nested),
                }
            }
            _ => nested(),
        };
        pair.map(|(_, close)| close)
    }

    /// The partner of a typographic or full-width bracket under `mm` in
    /// Markdown. `hx` has no node for these pairs and falls back to matching the
    /// paragraph text, so no other command knows them.
    fn text_partner(&self, pos: usize) -> Option<usize> {
        let ch = *self.chars.get(pos)?;
        let typographic = BRACKETS[ASCII_BRACKETS..]
            .iter()
            .any(|&(open, close)| ch == open || ch == close);
        let in_code_span = self
            .pairs
            .iter()
            .any(|pair| self.chars[pair.open] == '`' && pair.open < pos && pos < pair.close);
        if self.syntax != PairSyntax::Prose || !typographic || in_code_span {
            return None;
        }
        let blank = |line: usize| self.doc.line(line).chars().all(char::is_whitespace);
        let line = self.doc.char_to_line(pos);
        let first = (0..line).rev().find(|&at| blank(at)).map_or(0, |at| at + 1);
        let end = (line..self.doc.len_lines())
            .find(|&at| blank(at))
            .unwrap_or(self.doc.len_lines());
        let start = self.doc.line_to_char(first);
        let paragraph = self.doc.slice(start..self.doc.line_to_char(end));
        find_matching_bracket_plaintext(paragraph, pos - start).map(|at| start + at)
    }

    /// The `]` of `name[..]` or `a.name[..]` for a cursor on the path before `[`
    fn indexed_closer(&self, pos: usize) -> Option<usize> {
        let in_path = |ch: char| ch.is_alphanumeric() || matches!(ch, '_' | '.' | ':');
        if self.syntax != PairSyntax::Rust
            || self.region_at(pos) != Region::Code
            || !self.chars.get(pos).copied().is_some_and(in_path)
        {
            return None;
        }
        let bracket = pos + self.chars[pos..].iter().position(|&ch| !in_path(ch))?;
        // A range operator ends a path; the cursor may sit on its second dot.
        let path = &self.chars[pos - usize::from(pos > 0 && self.chars[pos] == '.')..bracket];
        (self.chars[bracket] == '[' && !path.array_windows().any(|pair| *pair == ['.', '.']))
            .then(|| self.partners.get(&bracket).copied())
            .flatten()
    }

    fn region_at(&self, pos: usize) -> Region {
        let started = self
            .comments
            .partition_point(|comment| comment.text.start <= pos);
        match started.checked_sub(1) {
            Some(last) if self.comments[last].text.contains(&pos) => Region::Comment(last),
            _ => Region::Code,
        }
    }

    /// Pair `()[]{}<>` and, line by line, the characters of `quote_chars` in
    /// `span`
    fn scan_prose(&mut self, span: std::ops::Range<usize>, region: Region, quote_chars: &[char]) {
        let mut brackets = BracketStack::default();
        let mut quotes: Vec<(char, usize)> = Vec::new();
        for at in span {
            let ch = self.chars[at];
            match ch {
                '\n' => quotes.clear(),
                _ if quote_chars.contains(&ch) => {
                    if let Some(slot) = quotes.iter().position(|&(open, _)| open == ch) {
                        let (_, open) = quotes.swap_remove(slot);
                        self.pairs.push(Pair {
                            open,
                            close: at,
                            region,
                        });
                    } else {
                        quotes.push((ch, at));
                    }
                }
                _ => {
                    if let Some(open) = brackets.step(ch, at, &BRACKETS[..ASCII_BRACKETS]) {
                        self.pairs.push(Pair {
                            open,
                            close: at,
                            region,
                        });
                    }
                }
            }
        }
    }

    /// Pair the brackets outside `spans`, the quotes of string literals and, in
    /// Rust, generic `<>`; scan every comment on its own
    fn scan_code(&mut self, spans: &[Span], string_quotes: &[char]) {
        let mut brackets = BracketStack::default();
        let mut angles = Angles::default();
        let mut spans = spans.iter().peekable();
        let mut at = 0;
        while at < self.chars.len() {
            if let Some(span) = spans.next_if(|span| span.start == at) {
                self.scan_span(span, string_quotes);
                at = span.end.max(at + 1);
                continue;
            }
            let ch = self.chars[at];
            if let Some(open) = brackets.step(ch, at, &BRACKETS[..ASCII_BRACKETS - 1]) {
                self.pairs.push(Pair {
                    open,
                    close: at,
                    region: Region::Code,
                });
            }
            if self.syntax == PairSyntax::Rust
                && let Some(open) = angles.step(&self.chars, at)
            {
                self.pairs.push(Pair {
                    open,
                    close: at,
                    region: Region::Code,
                });
            }
            at += 1;
        }
    }

    fn scan_span(&mut self, span: &Span, string_quotes: &[char]) {
        match span.kind {
            Kind::Comment => {
                let region = Region::Comment(self.comments.len());
                self.comments.push(self.comment(span));
                self.scan_prose(span.start..span.end, region, COMMENT_QUOTES);
            }
            // Raw strings, char literals and lifetimes have no quote pair.
            Kind::Str => {
                let (open, close) = (span.start, span.end - 1);
                if close > open
                    && string_quotes.contains(&self.chars[open])
                    && self.chars[close] == self.chars[open]
                {
                    self.pairs.push(Pair {
                        open,
                        close,
                        region: Region::Code,
                    });
                }
            }
            Kind::Code => {}
        }
    }

    /// Where `hx` searches inside the comment `span`. In Rust the `//`, `/*`
    /// and `*/` delimiters and the marker of a doc comment belong to the code
    /// around it, and a `///` or `//!` line owns its line break.
    fn comment(&self, span: &Span) -> Comment {
        if self.syntax != PairSyntax::Rust {
            return Comment {
                text: span.start..span.end,
                kind: CommentKind::Line,
            };
        }
        let text = &self.chars[span.start..span.end];
        let block = text.starts_with(&['/', '*']);
        let doc = match (block, text.get(2), text.get(3)) {
            (_, Some('!'), _) => true,
            (false, Some('/'), next) => next != Some(&'/'),
            (true, Some('*'), next) => !matches!(next, Some('*' | '/')),
            _ => false,
        };
        let end = if block {
            span.end - if text.ends_with(&['*', '/']) { 2 } else { 0 }
        } else {
            span.end + usize::from(doc && self.chars.get(span.end) == Some(&'\n'))
        };
        let kind = match (doc, block) {
            (true, _) => CommentKind::Doc,
            (false, true) => CommentKind::Block,
            (false, false) => CommentKind::Line,
        };
        Comment {
            text: span.start + 2 + usize::from(doc)..end,
            kind,
        }
    }
}

/// Openers waiting for their closer; a closer of another shape than the
/// innermost one drops what it skips over, and one with no opener is ignored
#[derive(Default)]
struct BracketStack(Vec<(char, usize)>);

impl BracketStack {
    /// The opener `ch` at `at` closes, if it is a closer of `pairs`
    fn step(&mut self, ch: char, at: usize, pairs: &[(char, char)]) -> Option<usize> {
        if pairs.iter().any(|&(open, _)| open == ch) {
            self.0.push((ch, at));
            return None;
        }
        let (wanted, _) = *pairs.iter().find(|&&(_, close)| close == ch)?;
        let slot = self.0.iter().rposition(|&(open, _)| open == wanted)?;
        let (_, open) = self.0[slot];
        self.0.truncate(slot);
        Some(open)
    }
}

/// A `<` that may open a generic list
struct Angle {
    open: usize,
    /// Round and square brackets open around it
    depth: usize,
    /// `<T as Trait>::`, which starts an expression or a type
    qualified: bool,
}

/// The generic lists still open while Rust code is scanned
#[derive(Default)]
struct Angles {
    open: Vec<Angle>,
    depth: usize,
}

impl Angles {
    /// Read the code character at `at`; returns the `<` it closes
    fn step(&mut self, chars: &[char], at: usize) -> Option<usize> {
        let before = at.checked_sub(1).map(|previous| chars[previous]);
        let after = chars.get(at + 1).copied();
        match chars[at] {
            '<' => match after {
                // Spaces, `<<` and `<=` make it an operator.
                Some(next) if !next.is_whitespace() && !matches!(next, '<' | '=') => {
                    let named = before.is_some_and(|ch| is_word(ch) || ch == ':');
                    self.open.push(Angle {
                        open: at,
                        depth: self.depth,
                        qualified: !named,
                    });
                }
                Some('\n' | '\r') => self.open.push(Angle {
                    open: at,
                    depth: self.depth,
                    qualified: false,
                }),
                _ => self.open.clear(),
            },
            // `->` and `=>`
            '>' if matches!(before, Some('-' | '=')) => {}
            '>' => return self.close(chars, at),
            '(' | '[' => self.depth += 1,
            ')' | ']' => {
                self.depth = self.depth.saturating_sub(1);
                self.open.retain(|angle| angle.depth <= self.depth);
            }
            ';' => self.open.retain(|angle| angle.depth < self.depth),
            '{' | '}' | '|' | '^' | '/' | '%' | '.' => self.open.clear(),
            '-' if after != Some('>') => self.open.clear(),
            '=' if after == Some('=') || before == Some('!') => self.open.clear(),
            '&' if after == Some('&') && chars.get(at + 2).is_some_and(|ch| ch.is_whitespace()) => {
                self.open.clear();
            }
            _ => {}
        }
        None
    }

    fn close(&mut self, chars: &[char], at: usize) -> Option<usize> {
        let angle = self.open.pop_if(|angle| angle.depth == self.depth)?;
        let rest = &chars[at + 1..];
        let closes = if angle.qualified {
            rest.starts_with(&[':', ':'])
        } else {
            // `c>d` and `>=` compare.
            !rest.first().is_some_and(|&ch| is_word(ch) || ch == '=')
        };
        if !closes {
            self.open.clear();
        }
        closes.then_some(angle.open)
    }
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
