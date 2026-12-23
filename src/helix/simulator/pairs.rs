//! The pairs `mm`, `mim`, `mam` and the `m` object of `md`/`mr` look up.
//!
//! `hx` reads them from the syntax tree. This index emulates the common cases
//! with one lexical pass per command: quotes of string literals pair, brackets
//! inside literals and comments are not code, a comment pairs its own brackets
//! and quotes, and Rust generic `<>` are told from operators by spacing. From
//! whitespace in a plain comment only the pair ending its text is found, when
//! the text starts with the same opener. From its text `mm` goes on to the next
//! closer of the comment. A Rust `//` comment leads on to the code around it
//! once that pair is passed. Markdown and Rust doc comments are read block by
//! block: from a word or a blank only the pair made of the first and last
//! punctuation of the block is found. A quote of prose matches the nearest
//! same quote among its siblings, the earlier ones first.
//! Explicit-character objects (`md(`, `mi"`) stay plaintext, as in `hx`, and
//! do not use it.

use std::collections::HashMap;
use std::num::NonZeroUsize;

use helix_core::match_brackets::{BRACKETS, find_matching_bracket_plaintext};
use helix_core::{Range, Rope};

use crate::helix::language::{Language, LanguageRules, PairSyntax};
use crate::helix::newline_indent::lexer::{Kind, Lexed, Span};

/// `()`, `{}`, `[]` and `<>`; [`BRACKETS`] continues with the typographic and
/// full-width pairs
const ASCII_BRACKETS: usize = 4;

const PROSE_QUOTES: &[char] = &['"', '\'', '`'];

/// Backticks pair in Markdown, not in a code comment
const COMMENT_QUOTES: &[char] = &['"', '\''];

/// Fenced Rust code takes its string quotes from its lexer
const RUST_FENCE_QUOTES: &[char] = &['`'];

/// ASCII punctuation the Markdown grammar of `hx` reads as part of a word
const WORD_PUNCTUATION: &[char] = &['$', '*', '_', '~'];

/// The part of a document a pair belongs to; a pair never crosses it
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Region {
    Code,
    /// The plain comment with this index
    Comment(usize),
    /// Rust doc comments; their pairs never leave a [`Block`]
    Doc,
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

/// One line of Markdown, of a document or of a doc comment
struct Line {
    number: usize,
    /// Its text, line break included
    text: std::ops::Range<usize>,
}

/// A Markdown block, which `hx` reads inline as one unit
struct Block {
    /// The text of each of its lines
    lines: Vec<std::ops::Range<usize>>,
    /// Where the first line begins past the block marker
    start: usize,
    /// The fence that opens it; code between fences keeps the plain pair
    /// matching
    fence: Option<Fence>,
    /// The same for blocks `hx` reads as one paragraph: those of doc comments
    /// parted only by code
    paragraph: usize,
}

impl Block {
    fn span(&self) -> std::ops::Range<usize> {
        self.start..self.lines.last().map_or(self.start, |line| line.end)
    }

    /// The positions of its text, without the gaps between the lines
    fn positions(&self) -> impl DoubleEndedIterator<Item = usize> {
        let lines = self.lines.iter().cloned().flatten();
        lines.filter(|&at| at >= self.start)
    }
}

/// A line of three backticks or tildes, which opens or closes fenced code
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fence {
    /// The backtick or tilde it is made of
    mark: char,
    /// How many of them; only as many of the same mark close it
    length: usize,
    code: FencedCode,
}

/// What `hx` parses the code after a fence as
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FencedCode {
    Rust,
    Other,
}

impl Fence {
    /// The fence `line` is, if it is one; a doc comment of `region`
    /// [`Region::Doc`] takes code of no named language for Rust
    fn of(line: &[char], region: Region) -> Option<Self> {
        let (mark, length, info) = Self::split(line)?;
        let info: String = info.iter().collect();
        let language = info.trim().split([',', ' ']).next().unwrap_or_default();
        let code = match language {
            "rust" | "rs" => FencedCode::Rust,
            "" | "ignore" | "should_panic" | "no_run" | "compile_fail" | "standalone_crate"
            | "custom"
                if region == Region::Doc =>
            {
                FencedCode::Rust
            }
            _ if region == Region::Doc && language.starts_with("edition") => FencedCode::Rust,
            _ => FencedCode::Other,
        };
        Some(Self { mark, length, code })
    }

    /// Whether a fence of `mark`, `length` long, closes this one
    fn is_closed_by(self, mark: char, length: usize) -> bool {
        self.mark == mark && length >= self.length
    }

    /// The mark and length of the fence `line` is, and what follows it
    fn split(line: &[char]) -> Option<(char, usize, &[char])> {
        let indent = line.iter().take_while(|ch| ch.is_whitespace()).count();
        let rest = &line[indent..];
        let &mark = rest.first().filter(|&&ch| matches!(ch, '`' | '~'))?;
        let length = rest.iter().take_while(|&&ch| ch == mark).count();
        let info = &rest[length..];
        // A backtick in the info string makes the line an inline code span.
        (length >= 3 && !(mark == '`' && info.contains(&'`'))).then_some((mark, length, info))
    }
}

/// What opens a Markdown line, and where its text starts
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    Paragraph,
    /// A heading ends with its line
    Heading(usize),
    ListItem(usize),
    Quote(usize),
}

impl Marker {
    fn of(line: &[char]) -> Self {
        let indent = line.iter().take_while(|ch| ch.is_whitespace()).count();
        let rest = &line[indent..];
        let gap = |at: usize| rest.get(at).is_none_or(|ch| ch.is_whitespace());
        let digits = rest.iter().take_while(|ch| ch.is_ascii_digit()).count();
        let hashes = rest.iter().take_while(|&&ch| ch == '#').count();
        match rest.first() {
            Some('#') if gap(hashes) => Self::Heading(indent + hashes),
            Some('>') => Self::Quote(indent + 1),
            Some('-' | '*' | '+') if gap(1) => {
                let task = matches!(rest.get(1..5), Some([' ', '[', ' ' | 'x' | 'X', ']']));
                Self::ListItem(indent + if task { 5 } else { 1 })
            }
            _ if digits > 0 && matches!(rest.get(digits), Some('.' | ')')) && gap(digits + 1) => {
                Self::ListItem(indent + digits + 1)
            }
            _ => Self::Paragraph,
        }
    }

    fn len(self) -> usize {
        match self {
            Self::Paragraph => 0,
            Self::Heading(len) | Self::ListItem(len) | Self::Quote(len) => len,
        }
    }
}

/// Where the walk `hx` makes outwards through a comment or a block ends
enum Walk {
    Found((usize, usize)),
    /// A step found no pair
    Lost,
    /// Past the end of the text, with this many pairs still wanted
    Past(NonZeroUsize),
}

/// Step from the end of `range` through `text`, one pair found by `step` at a
/// time, until the `count`th pair around the range
fn walk(
    range: Range,
    count: NonZeroUsize,
    text: std::ops::Range<usize>,
    step: impl Fn(usize) -> Option<(usize, usize)>,
) -> Walk {
    let (from, to) = (range.from(), range.to());
    let mut wanted = count;
    let mut at = to;
    while text.contains(&at) {
        let Some((open, close)) = step(at) else {
            return Walk::Lost;
        };
        if open <= from && close + 1 >= to {
            let Some(less) = NonZeroUsize::new(wanted.get() - 1) else {
                return Walk::Found((open, close));
            };
            // Without progress every further step finds this pair again.
            if close + 1 == at {
                return Walk::Found((open, close));
            }
            wanted = less;
        } else if close < at {
            return Walk::Lost;
        }
        at = close + 1;
    }
    Walk::Past(wanted)
}

/// For each position of `span`, the value of the last of `nodes` whose range
/// holds it; `nodes` come in the order their ranges start
fn innermost<T: Copy>(
    span: std::ops::Range<usize>,
    nodes: impl IntoIterator<Item = (std::ops::Range<usize>, T)>,
) -> Vec<Option<T>> {
    let mut nodes = nodes.into_iter().peekable();
    let mut open: Vec<(std::ops::Range<usize>, T)> = Vec::new();
    span.map(|at| {
        while let Some(node) = nodes.next_if(|(range, _)| range.start <= at) {
            open.push(node);
        }
        while open.pop_if(|(range, _)| range.end <= at).is_some() {}
        open.last().map(|&(_, value)| value)
    })
    .collect()
}

/// What stands between the parentheses of a Markdown link
struct Link {
    /// The first and last character of its title
    title: Option<(usize, usize)>,
}

/// The inline nodes of the Markdown blocks, read once so that no step of a
/// walk rescans the pairs
#[derive(Default)]
struct Inline {
    /// For each position, the ends of the innermost node strictly around it
    around: Vec<Option<(usize, usize)>>,
    /// For each position, the opener of the innermost node holding it, ends
    /// included
    level: Vec<Option<usize>>,
    /// Positions of brackets and quotes in order, by the paragraph and level
    /// of their pair
    siblings: HashMap<(usize, Option<usize>), Vec<usize>>,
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
    /// Markdown blocks in document order
    blocks: Vec<Block>,
    /// The Markdown links, by the `(` that follows their `]`
    links: HashMap<usize, Link>,
    /// For each position, the `(` of the outermost link whose parentheses hold it
    in_link: Vec<Option<usize>>,
    inline: Inline,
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
            blocks: Vec::new(),
            links: HashMap::new(),
            in_link: Vec::new(),
            inline: Inline::default(),
            syntax: language.pair_syntax,
        };
        match (language.pair_syntax, &language.newline) {
            (PairSyntax::Python | PairSyntax::Rust, Some(rules)) => {
                let lexed = Lexed::new(doc, language, rules);
                index.scan_code(lexed.spans(), rules.string_quotes);
                index.scan_blocks(&index.doc_comment_lines(), Region::Doc);
            }
            (PairSyntax::Markdown, _) => {
                index.scan_blocks(&index.lines_of(0..index.chars.len()), Region::Code);
            }
            _ => index.scan_prose(0..index.chars.len(), Region::Code, PROSE_QUOTES),
        }
        index.pairs.sort_unstable_by_key(|pair| pair.open);
        index.partners = index
            .pairs
            .iter()
            .flat_map(|pair| [(pair.open, pair.close), (pair.close, pair.open)])
            .collect();
        if !index.blocks.is_empty() {
            index.links = index.find_links();
            index.in_link = index.spans_of_links();
            index.inline = index.read_inline();
        }
        index
    }

    /// The `(` after a `]` that hold a link destination, not plain text
    fn find_links(&self) -> HashMap<usize, Link> {
        let blanks: Vec<usize> = (0..self.chars.len())
            .filter(|&at| self.chars[at].is_ascii_whitespace())
            .collect();
        self.pairs
            .iter()
            .filter(|pair| {
                self.chars[pair.open] == '(' && pair.open > 0 && self.chars[pair.open - 1] == ']'
            })
            .filter_map(|pair| {
                let link = self.read_link(pair.open + 1..pair.close, &blanks)?;
                let end = link.title.map_or(pair.close, |(start, _)| start);
                (!self.holds_angle_node(pair.open, end)).then_some((pair.open, link))
            })
            .collect()
    }

    /// For each position, the `(` of the outermost link whose parentheses hold
    /// it: `hx` reads no tag or autolink of a link nested in another
    fn spans_of_links(&self) -> Vec<Option<usize>> {
        let mut covered = 0;
        let spans = self
            .pairs
            .iter()
            .filter(|pair| self.links.contains_key(&pair.open))
            .filter(move |pair| {
                let outermost = pair.open >= covered;
                if outermost {
                    covered = pair.close;
                }
                outermost
            })
            .map(|pair| (pair.open + 1..pair.close, pair.open));
        innermost(0..self.chars.len(), spans)
    }

    /// The link `span` makes of its parentheses, if it holds an optional
    /// destination, then an optional title
    fn read_link(&self, span: std::ops::Range<usize>, blanks: &[usize]) -> Option<Link> {
        let start = self.past_gap(span.start, span.end);
        if start == span.end {
            return Some(Link { title: None });
        }
        let mut last = span.end - 1;
        while self.is_gap(last) {
            last -= 1;
        }
        let ends = (self.chars[start], self.chars[last]);
        // A title needs no destination before it.
        if last > start && matches!(ends, ('"', '"') | ('\'', '\'')) {
            return Some(Link {
                title: Some((start, last)),
            });
        }
        let end = if self.chars[start] == '<' {
            let inside = &self.chars[start + 1..span.end];
            let stop = inside
                .iter()
                .position(|&ch| matches!(ch, '<' | '>' | '\n'))?;
            (inside[stop] == '>').then_some(start + stop + 2)?
        } else {
            let next = blanks.partition_point(|&at| at < start);
            blanks.get(next).map_or(span.end, |&at| at.min(span.end))
        };
        let title = self.past_gap(end, span.end);
        if title == span.end {
            return Some(Link { title: None });
        }
        let quoted = matches!(
            (self.chars[title], self.chars[last]),
            ('"', '"') | ('\'', '\'') | ('(', ')')
        );
        (title > end && last > title && quoted).then_some(Link {
            title: Some((title, last)),
        })
    }

    /// Whether `pos` holds nothing of a Markdown text: a blank, or what opens a
    /// line of a doc comment
    fn is_gap(&self, pos: usize) -> bool {
        self.chars[pos].is_ascii_whitespace()
            || self.syntax != PairSyntax::Markdown && self.region_at(pos) != Region::Doc
    }

    fn past_gap(&self, mut at: usize, end: usize) -> usize {
        while at < end && self.is_gap(at) {
            at += 1;
        }
        at
    }

    fn read_inline(&self) -> Inline {
        let region = match self.syntax {
            PairSyntax::Markdown => Region::Code,
            _ => Region::Doc,
        };
        let pairs = || self.pairs.iter().filter(|pair| pair.region == region);
        let nodes = || pairs().filter(|pair| self.is_inline_node(pair.open, pair.close));
        let all = 0..self.chars.len();
        let around = nodes().map(|pair| (pair.open + 1..pair.close, (pair.open, pair.close)));
        let level = innermost(
            all.clone(),
            nodes().map(|pair| (pair.open..pair.close + 1, pair.open)),
        );
        let mut siblings: HashMap<_, Vec<usize>> = HashMap::new();
        for pair in pairs().filter(|pair| !COMMENT_QUOTES.contains(&self.chars[pair.open])) {
            let started = self
                .blocks
                .partition_point(|block| block.lines[0].start <= pair.open);
            let Some(block) = self.blocks[..started].last() else {
                continue;
            };
            let key = (block.paragraph, level[pair.open]);
            let ends = siblings.entry(key).or_default();
            ends.extend([pair.open, pair.close]);
        }
        // Every quote is a sibling, also one that pairs with none in turn.
        for block in self.blocks.iter().filter(|block| block.fence.is_none()) {
            for at in block.positions() {
                if COMMENT_QUOTES.contains(&self.chars[at]) {
                    let key = (block.paragraph, level[at]);
                    siblings.entry(key).or_default().push(at);
                }
            }
        }
        for ends in siblings.values_mut() {
            ends.sort_unstable();
        }
        Inline {
            around: innermost(all, around),
            level,
            siblings,
        }
    }

    /// The `count`th pair around `range`, innermost first, opener first
    pub(crate) fn enclosing(&self, range: Range, count: NonZeroUsize) -> Option<(usize, usize)> {
        // `hx` searches from the position after the range, not its last character.
        let to = range.to();
        // Without a grammar only punctuation there leads anywhere.
        if let Some((block, FencedCode::Other)) = self.fence_at(to) {
            let span = block.span();
            let step = |at| self.pair_in_fence(at, span.end);
            return match walk(range, count, span.clone(), step) {
                Walk::Found(pair) => Some(pair),
                Walk::Lost | Walk::Past(_) => None,
            };
        }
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
            Region::Doc => self.enclosing_in_block(region, range, count),
            Region::Code if self.syntax == PairSyntax::Markdown => {
                self.enclosing_in_block(region, range, count)
            }
            Region::Comment(index)
                if self.syntax == PairSyntax::Rust
                    && self.comments[index].kind == CommentKind::Line =>
            {
                self.enclosing_through_line_comment(index, range, count)
            }
            Region::Comment(index) if self.is_blank(to) => {
                self.pair_ending_comment(index).filter(|&(open, close)| {
                    count == NonZeroUsize::MIN && open <= range.from() && close + 1 >= to
                })
            }
            region => self.enclosing_in(region, range, count),
        }
    }

    /// `hx` reaches the code around a `//` comment only past a pair that ends
    /// the comment
    fn enclosing_through_line_comment(
        &self,
        index: usize,
        range: Range,
        count: NonZeroUsize,
    ) -> Option<(usize, usize)> {
        let region = Region::Comment(index);
        let text = self.comments[index].text.clone();
        let first = self.pairs.partition_point(|pair| pair.open < text.start);
        let own = self.pairs[first..]
            .iter()
            .take_while(|pair| pair.open < text.end)
            .filter(|pair| pair.region == region)
            .map(|pair| (pair.open..pair.close + 1, (pair.open, pair.close)));
        let around = innermost(text.clone(), own);
        let step = |at| {
            if self.is_blank(at) {
                // `hx` can hang behind that pair, where it never gets past it.
                self.pair_ending_comment(index)
                    .filter(|&(_, close)| close >= at)
            } else {
                around[at - text.start].or_else(|| self.pair_after(region, at))
            }
        };
        match walk(range, count, text.clone(), step) {
            Walk::Found(pair) => Some(pair),
            Walk::Lost => None,
            Walk::Past(wanted) => self.enclosing_in(Region::Code, range, wanted),
        }
    }

    /// The `count`th pair around `range` in the Markdown block it ends in
    fn enclosing_in_block(
        &self,
        region: Region,
        range: Range,
        count: NonZeroUsize,
    ) -> Option<(usize, usize)> {
        let Some(block) = self.block_at(range.to()) else {
            return self.enclosing_in(region, range, count);
        };
        match walk(range, count, self.block_text(block), |at| {
            self.pair_in_block(block, at)
        }) {
            Walk::Found(pair) => Some(pair),
            Walk::Lost | Walk::Past(_) => None,
        }
    }

    /// The pair `mm` finds from `pos`, on neither a bracket nor a quote, in a
    /// Markdown block
    fn around_in_block(&self, region: Region, pos: usize) -> Option<(usize, usize)> {
        let Some(block) = self.block_at(pos) else {
            return self.enclosing_in(region, Range::new(pos, pos + 1), NonZeroUsize::MIN);
        };
        self.block_text(block)
            .contains(&pos)
            .then(|| self.pair_in_block(block, pos))?
    }

    /// The span of `block` without its final line break: past its last
    /// character there is nothing to match from
    fn block_text(&self, block: &Block) -> std::ops::Range<usize> {
        let mut text = block.span();
        while text.end > text.start && matches!(self.chars[text.end - 1], '\n' | '\r') {
            text.end -= 1;
        }
        text
    }

    /// The pair `hx` finds from `pos` of a Markdown block: punctuation matches
    /// its siblings, a word or a blank the ends of the inline node around it
    fn pair_in_block(&self, block: &Block, pos: usize) -> Option<(usize, usize)> {
        let node = self.inline.around[pos];
        // The content of a code span or a tag is opaque, that of a link is not.
        if let Some((open, close)) = node
            && matches!(self.chars[open], '`' | '<')
        {
            return Some((open, close));
        }
        if self.is_punctuation(pos) {
            return self.sibling_pair(block, pos);
        }
        if node.is_some_and(|(open, _)| self.is_between_link_parts(open, pos)) {
            return None;
        }
        match node {
            Some((open, close)) => self
                .pair_of_ends((open + 1..close).filter(|&at| !self.is_gap(at)))
                // A link title stands apart from the destination before it.
                .filter(|&(start, _)| self.chars[open] != '(' || start <= pos)
                .or(Some((open, close))),
            None => self.pair_of_ends(block.positions()),
        }
    }

    /// Whether `pos` is a blank of the link opening at `open`, outside its
    /// title, where `hx` finds nothing
    fn is_between_link_parts(&self, open: usize, pos: usize) -> bool {
        self.links.get(&open).is_some_and(|link| {
            let in_title = |(start, end)| start < pos && pos < end;
            self.is_gap(pos) && !link.title.is_some_and(in_title)
        })
    }

    /// The block `pos` lies in
    fn containing_block(&self, pos: usize) -> Option<&Block> {
        let started = self.blocks.partition_point(|block| block.start <= pos);
        self.blocks[..started]
            .last()
            .filter(|block| block.span().contains(&pos))
    }

    /// The block `pos` lies in, unless it holds fenced code
    fn block_at(&self, pos: usize) -> Option<&Block> {
        self.containing_block(pos)
            .filter(|block| block.fence.is_none())
    }

    /// The fenced block `pos` lies in, with what its code is parsed as
    fn fence_at(&self, pos: usize) -> Option<(&Block, FencedCode)> {
        let block = self.containing_block(pos)?;
        Some((block, block.fence?.code))
    }

    /// The pair `hx` finds from the punctuation at `pos`: its own, else that
    /// of the first closer among `later`
    fn pair_among(
        &self,
        pos: usize,
        mut later: impl Iterator<Item = usize>,
    ) -> Option<(usize, usize)> {
        let closes = |at: usize| self.partner(at).is_some_and(|open| open < at);
        let close = match self.partner(pos) {
            Some(_) => self.partner(pos)?,
            None => later.find(|&at| closes(at))?,
        };
        let open = self.partner(close)?;
        Some((open.min(close), open.max(close)))
    }

    /// The pair `hx` finds from `pos` of a fence without a grammar that ends
    /// at `end`: from a word or a blank there is none
    fn pair_in_fence(&self, pos: usize, end: usize) -> Option<(usize, usize)> {
        self.is_punctuation(pos)
            .then(|| self.pair_among(pos, pos + 1..end))?
    }

    fn is_punctuation(&self, pos: usize) -> bool {
        self.chars
            .get(pos)
            .is_some_and(|ch| ch.is_ascii_punctuation() && !WORD_PUNCTUATION.contains(ch))
    }

    /// Whether `hx` parses the pair as an inline node of its own: a code span,
    /// an HTML tag, an autolink, a link label or a link destination
    fn is_inline_node(&self, open: usize, close: usize) -> bool {
        match self.chars[open] {
            '`' => true,
            '<' => match self.link_around(open) {
                // Inside a link only the `<` that starts the destination counts.
                Some(paren) => self.past_gap(paren + 1, close) == open,
                None => self.is_angle_node(open, close),
            },
            '[' => close > open + 1 && self.link_around(open).is_none(),
            '(' => self.links.contains_key(&open),
            _ => false,
        }
    }

    /// The `(` of the outermost link whose parentheses hold `pos`
    fn link_around(&self, pos: usize) -> Option<usize> {
        self.in_link.get(pos).copied().flatten()
    }

    /// Whether `<..>` at `open` and `close` is an HTML tag or an autolink
    fn is_angle_node(&self, open: usize, close: usize) -> bool {
        let inner = &self.chars[open + 1..close];
        is_autolink(inner) || is_html_tag(inner)
    }

    /// Whether the destination at `open + 1..end` holds a tag or an autolink
    /// past its start, which makes `hx` read no link there
    fn holds_angle_node(&self, open: usize, end: usize) -> bool {
        let start = self.past_gap(open + 1, end);
        (start + 1..end).any(|at| {
            self.chars[at] == '<'
                && self
                    .partners
                    .get(&at)
                    .is_some_and(|&close| close > at && self.is_angle_node(at, close))
        })
    }

    /// The pair of the punctuation at `pos` within its paragraph and inline
    /// node, inner nodes skipped
    fn sibling_pair(&self, block: &Block, pos: usize) -> Option<(usize, usize)> {
        let key = (block.paragraph, self.inline.level[pos]);
        let ends = self.inline.siblings.get(&key)?;
        let later = ends.partition_point(|&end| end <= pos);
        self.pair_among(pos, ends[later..].iter().copied())
    }

    /// The pair made of the first and last punctuation among `text`, unless an
    /// inline node hides either
    fn pair_of_ends(&self, text: impl DoubleEndedIterator<Item = usize>) -> Option<(usize, usize)> {
        let mut punctuation = text.filter(|&at| self.is_punctuation(at));
        let first = punctuation.next()?;
        let last = punctuation.next_back()?;
        let opens_node = self
            .partners
            .get(&first)
            .is_some_and(|&close| close > first && self.is_inline_node(first, close));
        let closes_node = self
            .partners
            .get(&last)
            .is_some_and(|&open| open < last && self.is_inline_node(open, last));
        if opens_node || closes_node {
            return None;
        }
        self.ending_pair(first, last)
    }

    /// The first pair of `region` that opens after `pos`
    fn pair_after(&self, region: Region, pos: usize) -> Option<(usize, usize)> {
        let after = self.pairs.partition_point(|pair| pair.open <= pos);
        self.pairs[after..]
            .iter()
            .find(|pair| pair.region == region)
            .map(|pair| (pair.open, pair.close))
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
        self.ending_pair(first, close)
    }

    /// The pair closing on `close` of a text whose outermost characters are
    /// `first` and `close`
    fn ending_pair(&self, first: usize, close: usize) -> Option<(usize, usize)> {
        let open = match self.partner(close) {
            Some(partner) if partner < close => {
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
            _ if matches!(self.fence_at(from), Some((_, FencedCode::Rust))) => Closer::Parent,
            (PairSyntax::Prose | PairSyntax::Markdown, _)
            | (_, Region::Comment(_) | Region::Doc) => Closer::Own,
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

    /// The other end of the pair `pos` belongs to
    fn partner(&self, pos: usize) -> Option<usize> {
        match self.sibling_quotes(pos) {
            Some((before, after)) => before.or(after),
            None => self.partners.get(&pos).copied(),
        }
    }

    /// Where `mm` sends a cursor at `pos`: the partner of the character under
    /// it, else in Rust the `]` of the index the name under it starts, else the
    /// closer of the enclosing pair
    pub(crate) fn matching(&self, pos: usize) -> Option<usize> {
        self.partner(pos)
            .or_else(|| self.text_partner(pos))
            .or_else(|| self.indexed_closer(pos))
            .or_else(|| self.closer_around(pos))
    }

    /// The nearest same quote before and after the one at `pos` among its
    /// siblings: those of its comment, of its paragraph in the same inline
    /// node, or of its fenced block without a grammar. `None` for what is not
    /// such a quote.
    fn sibling_quotes(&self, pos: usize) -> Option<(Option<usize>, Option<usize>)> {
        let quote = *self.chars.get(pos).filter(|ch| PROSE_QUOTES.contains(ch))?;
        let same = |&at: &usize| self.chars[at] == quote;
        if let Some((block, code)) = self.fence_at(pos) {
            if code == FencedCode::Rust {
                return None;
            }
            let lines = block.lines.partition_point(|line| line.start <= pos);
            let line = lines.checked_sub(1)?;
            self.content(block, &block.lines[line..lines])
                .find(|&at| at == pos)?;
            let before = self.content(block, &block.lines[..=line]).rev();
            let after = self.content(block, &block.lines[line..]);
            return Some((
                before.skip_while(|&at| at >= pos).find(same),
                after.skip_while(|&at| at <= pos).find(same),
            ));
        }
        if !COMMENT_QUOTES.contains(&quote) {
            return None;
        }
        if let Region::Comment(index) = self.region_at(pos) {
            let text = self.comments[index].text.clone();
            return Some((
                (text.start..pos).rev().find(same),
                (pos + 1..text.end).find(same),
            ));
        }
        let block = self.block_at(pos)?;
        let key = (block.paragraph, self.inline.level[pos]);
        let ends = self.inline.siblings.get(&key)?;
        let found = ends.binary_search(&pos).ok()?;
        Some((
            ends[..found].iter().copied().rev().find(same),
            ends[found + 1..].iter().copied().find(same),
        ))
    }

    /// The positions of `lines` of `block`, without its fences, which pair with
    /// nothing
    fn content<'a>(
        &'a self,
        block: &Block,
        lines: &'a [std::ops::Range<usize>],
    ) -> impl DoubleEndedIterator<Item = usize> + 'a {
        let open = block.fence;
        let kept = lines.iter().filter(move |line| {
            let fence = Fence::split(&self.chars[(*line).clone()]);
            open.is_none_or(|open| {
                fence.is_none_or(|(mark, length, _)| !open.is_closed_by(mark, length))
            })
        });
        kept.cloned().flatten()
    }

    /// The closer `mm` goes to from a cursor on neither a bracket nor a quote
    fn closer_around(&self, pos: usize) -> Option<usize> {
        if let Some((block, FencedCode::Other)) = self.fence_at(pos) {
            let pair = self.pair_in_fence(pos, block.span().end);
            return pair.map(|(_, close)| close);
        }
        let region = self.region_at(pos);
        // `mm` searches from the cursor itself.
        let nested = || self.enclosing_in(region, Range::new(pos, pos + 1), NonZeroUsize::MIN);
        let pair = match region {
            Region::Doc => self.around_in_block(region, pos),
            Region::Code if self.syntax == PairSyntax::Markdown => {
                self.around_in_block(region, pos)
            }
            Region::Comment(index) if self.is_blank(pos) => {
                let ending = self.pair_ending_comment(index);
                // Only `//` comments use it from outside: `hx` can hang there on delimited ones.
                if self.comments[index].kind == CommentKind::Line {
                    ending
                } else {
                    ending.filter(|&(open, close)| (open..close).contains(&pos))
                }
            }
            // From its text `hx` goes on to the next closer of the comment.
            Region::Comment(index) => {
                return (pos + 1..self.comments[index].text.end)
                    .find(|&at| self.partner(at).is_some_and(|open| open < at));
            }
            Region::Code => nested(),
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
        let prose = matches!(self.syntax, PairSyntax::Prose | PairSyntax::Markdown);
        if !prose || !typographic || in_code_span {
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
            Some(last) if self.comments[last].text.contains(&pos) => {
                if self.comments[last].kind == CommentKind::Doc {
                    Region::Doc
                } else {
                    Region::Comment(last)
                }
            }
            _ => Region::Code,
        }
    }

    /// The lines of `span`, cut to it
    fn lines_of(&self, span: std::ops::Range<usize>) -> Vec<Line> {
        let mut start = span.start;
        let mut number = self.doc.char_to_line(start);
        let mut lines = Vec::new();
        for at in span.clone() {
            if self.chars[at] == '\n' || at + 1 == span.end {
                lines.push(Line {
                    number,
                    text: start..at + 1,
                });
                start = at + 1;
                number += 1;
            }
        }
        lines
    }

    fn doc_comment_lines(&self) -> Vec<Line> {
        self.comments
            .iter()
            .filter(|comment| comment.kind == CommentKind::Doc)
            .flat_map(|comment| self.lines_of(comment.text.clone()))
            .collect()
    }

    /// Cut Markdown `lines` into blocks and pair the characters of each on its own
    fn scan_blocks(&mut self, lines: &[Line], region: Region) {
        let first = self.blocks.len();
        let mut fenced: Option<Fence> = None;
        let mut previous: Option<(usize, Marker)> = None;
        for line in lines {
            let chars = &self.chars[line.text.clone()];
            let marker = Marker::of(chars);
            // Inside fenced code only what closes it is a fence.
            let fence = Fence::of(chars, region).filter(|fence| {
                fenced.is_none_or(|open| open.is_closed_by(fence.mark, fence.length))
            });
            // Whether the line goes on with the paragraph above it.
            let follows = previous.is_some_and(|(_, above)| {
                fenced.is_some()
                    || fence.is_none()
                        && !matches!(above, Marker::Heading(_))
                        && (marker == Marker::Paragraph
                            || matches!((above, marker), (Marker::Quote(_), Marker::Quote(_))))
            });
            let joins = follows && previous.is_some_and(|(number, _)| number + 1 == line.number);
            let blank = chars.iter().all(|ch| ch.is_whitespace());
            match self.blocks[first..].last_mut().filter(|_| joins) {
                Some(block) => block.lines.push(line.text.clone()),
                None if !blank || fenced.is_some() => {
                    let above = self.blocks[first..].last().filter(|_| follows);
                    let paragraph = above.map_or(self.blocks.len(), |block| block.paragraph);
                    self.blocks.push(Block {
                        lines: vec![line.text.clone()],
                        start: line.text.start + marker.len(),
                        // An open fence reaches into the next doc comment, as in `hx`.
                        fence: fenced.or(fence),
                        paragraph,
                    });
                }
                None => {}
            }
            // The closing fence ends its block, so nothing joins it.
            let closed = fenced.is_some() && fence.is_some();
            if fence.is_some() {
                fenced = if closed { None } else { fence };
            }
            previous = ((fenced.is_some() || !blank) && !closed).then_some((line.number, marker));
        }
        for at in first..self.blocks.len() {
            let block = &self.blocks[at];
            let code = block.fence.map(|fence| fence.code);
            let mut text: Vec<usize> = self.content(block, &block.lines).collect();
            match code {
                None => {
                    // Without the line breaks, quotes pair across the lines of a block.
                    text.retain(|&at| self.chars[at] != '\n');
                    self.scan_prose(text, region, PROSE_QUOTES);
                }
                // Fenced code pairs its quotes line by line.
                Some(FencedCode::Other) => self.scan_prose(text, region, PROSE_QUOTES),
                Some(FencedCode::Rust) => self.scan_rust_fence(&text, region),
            }
        }
    }

    /// Pair the brackets of the Rust code at `positions` outside its string
    /// literals, and the quotes of those literals
    fn scan_rust_fence(&mut self, positions: &[usize], region: Region) {
        let language = Language::Rs.rules();
        let Some(rules) = &language.newline else {
            return;
        };
        let code: String = positions.iter().map(|&at| self.chars[at]).collect();
        let lexed = Lexed::new(&Rope::from_str(&code), language, rules);
        let mut literal = vec![false; positions.len()];
        for span in lexed.spans().iter().filter(|span| span.kind == Kind::Str) {
            let (open, close) = (positions[span.start], positions[span.end - 1]);
            // A literal left open hides nothing: `hx` cannot parse it.
            if close > open && matches!(self.chars[close], '"' | '\'' | '#') {
                literal[span.start..span.end].fill(true);
                self.push_string(open, close, rules.string_quotes, region);
            }
        }
        let unmasked = positions.iter().zip(literal).filter(|&(_, masked)| !masked);
        self.scan_prose(unmasked.map(|(&at, _)| at), region, RUST_FENCE_QUOTES);
    }

    /// Pair the ends of a literal that are quotes of `quotes`: raw strings,
    /// char literals and lifetimes have no quote pair
    fn push_string(&mut self, open: usize, close: usize, quotes: &[char], region: Region) {
        if close > open
            && quotes.contains(&self.chars[open])
            && self.chars[close] == self.chars[open]
        {
            self.pairs.push(Pair {
                open,
                close,
                region,
            });
        }
    }

    /// Pair `()[]{}<>` and, line by line, the characters of `quote_chars` in
    /// `span`
    fn scan_prose(
        &mut self,
        text: impl IntoIterator<Item = usize>,
        region: Region,
        quote_chars: &[char],
    ) {
        let mut brackets = BracketStack::default();
        let mut quotes: Vec<(char, usize)> = Vec::new();
        for at in text {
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
                let comment = self.comment(span);
                // Doc comments are paired later, across their lines.
                if comment.kind != CommentKind::Doc {
                    let region = Region::Comment(self.comments.len());
                    self.scan_prose(span.start..span.end, region, COMMENT_QUOTES);
                }
                self.comments.push(comment);
            }
            Kind::Str => {
                self.push_string(span.start, span.end - 1, string_quotes, Region::Code);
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

/// Whether `inner`, between `<` and `>`, is a URI or an email address
fn is_autolink(inner: &[char]) -> bool {
    if inner.iter().any(|&ch| ch.is_whitespace() || ch == '<') {
        return false;
    }
    let at = inner.iter().position(|&ch| ch == '@');
    let email = at.is_some_and(|at| at > 0 && at + 1 < inner.len());
    let scheme = prefix_len(inner, |ch| {
        ch.is_ascii_alphanumeric() || matches!(ch, '+' | '.' | '-')
    });
    email
        || (2..=32).contains(&scheme)
            && inner[0].is_ascii_alphabetic()
            && inner.get(scheme) == Some(&':')
}

/// Whether `inner`, between `<` and `>`, is an opening or closing HTML tag, as
/// the Markdown grammar of `hx` reads one: every attribute has a value
fn is_html_tag(inner: &[char]) -> bool {
    let (closing, inner) = match inner {
        ['/', rest @ ..] => (true, rest),
        _ => (false, inner),
    };
    if !inner.first().is_some_and(char::is_ascii_alphabetic) {
        return false;
    }
    let named = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_');
    let mut rest = &inner[prefix_len(inner, named)..];
    loop {
        let gap = prefix_len(rest, char::is_whitespace);
        let attribute = &rest[gap..];
        if attribute.is_empty() || !closing && attribute == ['/'] {
            return true;
        }
        let name = prefix_len(attribute, |ch| named(ch) || matches!(ch, ':' | '.'));
        if closing || gap == 0 || name == 0 {
            return false;
        }
        let after = &attribute[name + prefix_len(&attribute[name..], char::is_whitespace)..];
        let ['=', value @ ..] = after else {
            return false;
        };
        rest = match &value[prefix_len(value, char::is_whitespace)..] {
            [quote @ ('"' | '\''), quoted @ ..] => {
                let Some(end) = quoted.iter().position(|ch| ch == quote) else {
                    return false;
                };
                &quoted[end + 1..]
            }
            unquoted => {
                let length = prefix_len(unquoted, |ch| {
                    !ch.is_whitespace() && !matches!(ch, '"' | '\'' | '=' | '<' | '>' | '`')
                });
                if length == 0 {
                    return false;
                }
                &unquoted[length..]
            }
        };
    }
}

/// How many leading characters of `chars` are `wanted`
fn prefix_len(chars: &[char], wanted: impl Fn(char) -> bool) -> usize {
    chars.iter().take_while(|&&ch| wanted(ch)).count()
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
