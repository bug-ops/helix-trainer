//! Where `Tab` goes in a Rust statement written on one line, read without a
//! syntax tree.

/// Words that are no name `Tab` can stop behind
const KEYWORDS: &[&str] = &["break", "continue", "let", "return", "use"];

/// Words that start something other than a `let`, a `use` or an expression
const OTHER_STARTS: &[&str] = &[
    "async",
    "const",
    "else",
    "enum",
    "extern",
    "fn",
    "for",
    "if",
    "impl",
    "loop",
    "macro_rules",
    "match",
    "mod",
    "pub",
    "static",
    "struct",
    "trait",
    "type",
    "union",
    "unsafe",
    "while",
];

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// The first position from `from` with no bracket opened since `from` still
/// open where `ends` holds
fn at_depth_zero(line: &[char], from: usize, ends: impl Fn(usize) -> bool) -> Option<usize> {
    let mut depth = 0_usize;
    (from..line.len()).find(|&at| {
        let found = depth == 0 && ends(at);
        match line[at] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        found
    })
}

/// Whether the `{` after `before` belongs to it, as the body of a struct
/// literal does to the path that names the struct
fn opens_struct(before: &[char]) -> bool {
    let name = before
        .iter()
        .rposition(|&ch| !is_word(ch))
        .map_or(0, |at| at + 1);
    before.get(name).is_some_and(|ch| !ch.is_numeric()) && !before[..name].ends_with(&['.'])
}

/// Whether every bracket of `line` is closed on it, in order
fn is_balanced(line: &[char]) -> bool {
    line.iter().try_fold(0_usize, |depth, ch| match ch {
        '(' | '[' | '{' => Some(depth + 1),
        ')' | ']' | '}' => depth.checked_sub(1),
        _ => Some(depth),
    }) == Some(0)
}

/// The length of `item` without its `,`, when it is a field, variant or path of
/// a list rather than a statement: it ends in a `,` or reads `name: ..`, and is
/// no match arm
fn list_item_len(item: &[char]) -> Option<usize> {
    let name = item.iter().take_while(|&&ch| is_word(ch)).count();
    let rest = &item[name..];
    let rest = &rest[rest.iter().take_while(|ch| ch.is_whitespace()).count()..];
    let is_field = name > 0 && rest.starts_with(&[':']) && !rest.starts_with(&[':', ':']);
    let before_comma = item.strip_suffix(&[',']);
    let is_arm = at_depth_zero(item, 0, |at| item[at..].starts_with(&['=', '>'])).is_some();
    if is_arm || before_comma.is_none() && !is_field {
        return None;
    }
    let value = before_comma.unwrap_or(item);
    value
        .iter()
        .rposition(|ch| !ch.is_whitespace())
        .map(|last| last + 1)
}

/// The column `Tab` moves a cursor at `col` of `line` to, when `line` holds a
/// whole `let`, `use` or expression statement around it, or an item of a list
/// that opens on an earlier line
///
/// `line` has its strings and comments blanked, and `col` is outside them and
/// outside every bracket opened on it. `in_block` says that a `{` of an earlier
/// line is open around it. `None` leaves the cursor to the bracket rule.
pub(super) fn tab_target(line: &[char], col: usize, in_block: bool) -> Option<usize> {
    let end = line.iter().rposition(|ch| !ch.is_whitespace())? + 1;
    let line = &line[..end];
    let indent = line.iter().position(|ch| !ch.is_whitespace())?;
    if col <= indent || col >= end || !is_balanced(line) {
        return None;
    }
    let mut start = indent;
    while let Some(semicolon) = at_depth_zero(line, start, |at| line[at] == ';') {
        if semicolon >= col {
            break;
        }
        start = semicolon + 1;
    }
    start += line[start..].iter().position(|ch| !ch.is_whitespace())?;
    if col < start || matches!(line[start], '#' | '.' | '{' | '}') {
        return None;
    }
    let word: String = line[start..]
        .iter()
        .take_while(|&&ch| is_word(ch))
        .collect();
    if OTHER_STARTS.contains(&word.as_str()) {
        return None;
    }
    if line[col] == ';' {
        return Some(col + 1);
    }

    let word_start = line[..col]
        .iter()
        .rposition(|&ch| !is_word(ch))
        .map_or(0, |at| at + 1);
    let word_end = col + line[col..].iter().take_while(|&&ch| is_word(ch)).count();
    let under: String = line[word_start..word_end].iter().collect();
    if word_end > col && !KEYWORDS.contains(&under.as_str()) {
        return Some(word_end);
    }

    let semicolon = at_depth_zero(line, start, |at| line[at] == ';');
    if in_block
        && semicolon.is_none()
        && let Some(len) = list_item_len(&line[start..])
    {
        // From the `,` on, `hx` goes past the whole list.
        return (col < start + len).then_some(start + len);
    }
    match word.as_str() {
        "let" | "use" => {
            let value = if word == "use" {
                Some(start + word.len())
            } else {
                at_depth_zero(line, start, |at| line[at] == '=').map(|at| at + 1)
            };
            let value = value.and_then(|from| {
                Some(from + line[from..].iter().position(|ch| !ch.is_whitespace())?)
            });
            let past_value = value.is_some_and(|value| col >= value);
            match semicolon {
                Some(semicolon) if past_value => Some(semicolon),
                Some(semicolon) => Some(semicolon + 1),
                None => Some(end),
            }
        }
        _ => {
            let block = at_depth_zero(line, start, |at| {
                line[at..].starts_with(&[' ', '{']) && !opens_struct(&line[..at])
            });
            let stop = [semicolon, block]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(end);
            let before = line[..col].iter().rfind(|ch| !ch.is_whitespace());
            let after = line[col..].iter().find(|ch| !ch.is_whitespace());
            let between_words = line[col].is_whitespace()
                && before.is_some_and(|&ch| is_word(ch))
                && after.is_some_and(|&ch| is_word(ch));
            // Inside a block `hx` reads two bare words as no statement of
            // their own, `return` and its value excepted.
            let bare = between_words && !KEYWORDS.contains(&word.as_str());
            (col < stop && !(in_block && bare)).then_some(stop)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tab_target;

    fn target(line: &str, col: usize) -> Option<usize> {
        tab_target(&line.chars().collect::<Vec<_>>(), col, true)
    }

    #[test]
    fn cursor_outside_the_statement_is_left_to_the_bracket_rule() {
        assert_eq!(target("    foo;", 5), Some(7));
        assert_eq!(target("    foo;", 4), None);
        assert_eq!(target("    foo;", 8), None);
        assert_eq!(target("    ", 2), None);
        assert_eq!(target("a;   b", 2), None);
    }

    #[test]
    fn lines_that_hold_no_whole_statement_are_left_to_the_bracket_rule() {
        assert_eq!(target("foo) bar", 1), None);
        assert_eq!(target("    .baz();", 6), None);
        assert_eq!(target("const X: u8 = 1;", 8), None);
    }
}
