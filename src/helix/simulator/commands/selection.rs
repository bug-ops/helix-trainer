//! Selection commands (s, S, Alt-s, &, _, Alt--, Alt-_, C, Alt-C, K, Alt-K, Ctrl-c)

use crate::helix::error::SimulatorError;
use crate::helix::indent::TabWidth;
use crate::helix::language::LanguageRules;
use crate::helix::register::WriteTarget;
use crate::helix::simulator::search_state::compile_smart_case;
use crate::helix::simulator::{EditorMode, HelixSimulator, check_document_len};
use crate::limits::MAX_REGEX_SELECTION_MATCHES;
use helix_core::comment::{
    create_block_comment_transaction, find_block_comments, split_lines_of_selection,
    toggle_line_comments,
};
use helix_core::graphemes::{ensure_grapheme_boundary_prev, grapheme_width};
use helix_core::line_ending::line_end_char_index;
use helix_core::movement::{Direction, backwards_skip_while, skip_while};
use helix_core::ropey::RopeSlice;
use helix_core::selection::{
    keep_or_remove_matches, select_on_matches, split_on_matches, split_on_newline,
};
use helix_core::syntax::config::BlockCommentToken;
use helix_core::{Range, Rope, Selection, Transaction};
use helix_stdx::rope::{Regex, RopeSliceExt};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::num::NonZeroUsize;

/// `(row, visual column)` of `pos`: tabs advance to the next `tab_width` stop
/// and every other grapheme counts its display width, as `hx` `align_selections`
pub(in crate::helix::simulator) fn visual_position(
    slice: RopeSlice,
    pos: usize,
    tab_width: TabWidth,
) -> (usize, usize) {
    let row = slice.char_to_line(pos);
    let pos = ensure_grapheme_boundary_prev(slice, pos);
    let prefix = slice.slice(slice.line_to_char(row)..pos);
    // The view follows the cursor after every replayed step, so a long ASCII
    // line must not be walked grapheme by grapheme.
    let col = if prefix.len_bytes() == prefix.len_chars() {
        ascii_width(prefix, tab_width)
    } else {
        grapheme_columns(prefix, tab_width)
    };
    (row, col)
}

/// [`grapheme_columns`] of ASCII text within one line: a column per character
fn ascii_width(prefix: RopeSlice, tab_width: TabWidth) -> usize {
    prefix.chunks().fold(0, |col, chunk| {
        let mut parts = chunk.split('\t');
        let col = col + parts.next().map_or(0, str::len);
        parts.fold(col, |col, part| tab_width.next_stop(col) + part.len())
    })
}

/// The visual column after `prefix`, the start of a line
fn grapheme_columns(prefix: RopeSlice, tab_width: TabWidth) -> usize {
    prefix.graphemes().fold(0, |col, grapheme| {
        if grapheme == "\t" {
            tab_width.next_stop(col)
        } else {
            col + grapheme_width(&Cow::from(grapheme))
        }
    })
}

/// `range` without the whitespace (line breaks included) at either end, or
/// `None` when it covers nothing else
///
/// A cursor (an empty range) covers the character under it and stays a cursor.
fn trim_range(text: RopeSlice, range: Range) -> Option<Range> {
    let covered = range.min_width_1(text);
    if covered.slice(text).chars().all(char::is_whitespace) {
        return None;
    }
    if range.is_empty() {
        return Some(range);
    }
    let start = skip_while(text, range.from(), char::is_whitespace).unwrap_or(range.from());
    let end = backwards_skip_while(text, range.to(), char::is_whitespace).unwrap_or(range.to());
    Some(Range::new(start, end).with_direction(range.direction()))
}

/// Trim whitespace from selections (_ command), as `hx` `trim_selections`
///
/// Every range is trimmed and ranges that are all whitespace are dropped. The
/// primary stays the range overlapping the old one, else the last. When nothing
/// but whitespace is selected, only the primary cursor remains.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn trim_selections<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    let text = sim.doc.slice(..);
    let primary = sim.selection.primary();
    let ranges: Vec<Range> = sim
        .selection
        .iter()
        .filter_map(|&range| trim_range(text, range))
        .collect();

    sim.selection = if ranges.is_empty() {
        Selection::point(primary.cursor(text))
    } else {
        let covered_primary = primary.min_width_1(text);
        let index = ranges
            .iter()
            .position(|range| range.min_width_1(text).overlaps(&covered_primary))
            .unwrap_or(ranges.len() - 1);
        Selection::new(ranges.into(), index)
    };
    Ok(())
}

/// Merge all selections into one range spanning from the first to the last (Alt-- command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn merge_selections<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    sim.selection = sim.selection.clone().merge_ranges();
    Ok(())
}

/// The char index on `row` at visual column `col`, or the start of the grapheme
/// that column falls inside; the inverse of [`visual_position`]
fn pos_at_visual(slice: RopeSlice, row: usize, col: usize, tab_width: TabWidth) -> usize {
    let row = row.min(slice.len_lines() - 1);
    let line_start = slice.line_to_char(row);
    let line_end = line_end_char_index(&slice, row);
    let mut remaining = col;
    let mut offset = 0;
    for grapheme in slice.slice(line_start..line_end).graphemes() {
        let width = if grapheme == "\t" {
            let at = col - remaining;
            tab_width.next_stop(at) - at
        } else {
            grapheme_width(&Cow::from(grapheme))
        };
        if width > remaining {
            break;
        }
        remaining -= width;
        offset += grapheme.chars().count();
    }
    line_start + offset
}

/// Copy the primary range to the nearest line in `direction` that reaches its
/// visual columns, as `hx` `copy_selection_on_line`: shorter lines are
/// skipped, tabs count at the language tab width, and nothing happens when no
/// line is left. The copy becomes the primary range; the other ranges are not
/// copied (a user-approved simplification).
fn copy_selection_on_line<M: EditorMode>(sim: &mut HelixSimulator<M>, direction: Direction) {
    let text = sim.doc.slice(..);
    let tab_width = sim.language.tab_width;
    let range = sim.selection.primary();
    // hx ranges are head-exclusive; a point here stands for the one character under it.
    let (head, anchor) = match range.anchor.cmp(&range.head) {
        Ordering::Less => (range.head - 1, range.anchor),
        Ordering::Equal => (range.head, range.anchor),
        Ordering::Greater => (range.head, range.anchor - 1),
    };
    let (head_row, head_col) = visual_position(text, head, tab_width);
    let (anchor_row, anchor_col) = visual_position(text, anchor, tab_width);
    let height = head_row.abs_diff(anchor_row) + 1;

    for step in 1.. {
        let offset = step * height;
        let (anchor_to, head_to) = match direction {
            Direction::Forward => (anchor_row + offset, head_row + offset),
            Direction::Backward => (
                anchor_row.saturating_sub(offset),
                head_row.saturating_sub(offset),
            ),
        };
        if anchor_to >= text.len_lines() || head_to >= text.len_lines() {
            return;
        }
        let new_anchor = pos_at_visual(text, anchor_to, anchor_col, tab_width);
        let new_head = pos_at_visual(text, head_to, head_col, tab_width);
        if visual_position(text, new_anchor, tab_width).1 == anchor_col
            && visual_position(text, new_head, tab_width).1 == head_col
        {
            let copy = if range.is_empty() {
                Range::point(new_head)
            } else {
                Range::point(new_anchor).put_cursor(text, new_head, true)
            };
            let mut ranges = sim.selection.ranges().to_vec();
            ranges.push(copy);
            let primary = ranges.len() - 1;
            sim.selection = Selection::new(ranges.into(), primary);
            return;
        }
        if anchor_to == 0 && head_to == 0 {
            return;
        }
    }
}

/// Copy selection to next line (C command)
///
/// Copies the primary range one line down at the same visual columns,
/// skipping lines too short to hold it, so a selection is copied whole and a
/// cursor stays a cursor. Preserves existing ranges - the copy becomes the
/// primary selection.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn copy_selection_next_line<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    copy_selection_on_line(sim, Direction::Forward);
    Ok(())
}

/// Copy selection to previous line (Alt-C command)
///
/// The upward twin of [`copy_selection_next_line`].
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn copy_selection_prev_line<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    copy_selection_on_line(sim, Direction::Backward);
    Ok(())
}

/// Line or block commenting of `selection`, ported from the closure of `hx`
/// 25.07.1 `toggle_comments`
///
/// A language with line tokens only toggles those. Otherwise text already
/// wrapped in block comments (line by line, else range by range) is unwrapped,
/// a language without line tokens wraps each line, and everything else toggles
/// line comments, with `//` when the language has no token.
fn comment_transaction(doc: &Rope, selection: &Selection, language: &LanguageRules) -> Transaction {
    let line_token = language.line_comment;
    let block_tokens: Vec<BlockCommentToken> = language
        .block_comment_tokens
        .iter()
        .map(|&(start, end)| BlockCommentToken {
            start: start.to_string(),
            end: end.to_string(),
        })
        .collect();
    if line_token.is_some() && block_tokens.is_empty() {
        return toggle_line_comments(doc, selection, line_token);
    }

    let text = doc.slice(..);
    let fallback = [BlockCommentToken::default()];
    let tokens: &[BlockCommentToken] = if block_tokens.is_empty() {
        &fallback
    } else {
        &block_tokens
    };
    let lines = split_lines_of_selection(text, selection);
    let (lines_commented, line_changes) = find_block_comments(tokens, text, &lines);
    if lines_commented {
        return create_block_comment_transaction(doc, &lines, true, line_changes).0;
    }

    // A cursor is a one-character range in hx, so it counts as uncommented text.
    let covered = selection.clone().transform(|range| range.min_width_1(text));
    let (commented, changes) = find_block_comments(tokens, text, &covered);
    if commented {
        return create_block_comment_transaction(doc, &covered, true, changes).0;
    }

    if line_token.is_none() && !block_tokens.is_empty() {
        return create_block_comment_transaction(doc, &lines, false, line_changes).0;
    }
    toggle_line_comments(doc, selection, Some(line_token.unwrap_or("//")))
}

/// Toggle line or block comments (Ctrl-c command)
///
/// # Errors
///
/// [`SimulatorError::DocumentTooLarge`] when the result would exceed the document
/// size cap.
pub fn toggle_comments<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    let transaction = comment_transaction(&sim.doc, &sim.selection, sim.language);
    sim.apply_transaction(&transaction)?;
    Ok(())
}

/// Split selection on newlines (Alt-s command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn split_selection_newlines<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let slice = sim.doc.slice(..);
    sim.selection = split_on_newline(slice, &sim.selection);
    Ok(())
}

/// Align selections to columns (`&` command)
///
/// Selections on one line form columns by their order on that line; each
/// column is padded with spaces before its ranges so the ranges end at the
/// same visual column. Mirrors `hx` 25.07.1, including the per-column row
/// bookkeeping of already inserted padding.
///
/// # Errors
///
/// Returns a [`SimulatorError`] when a range spans several lines; nothing changes.
///
/// [`SimulatorError::DocumentTooLarge`] when the result would exceed the document
/// size cap.
pub(crate) fn align_selections<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let slice = sim.doc.slice(..);
    let tab_width = sim.language.tab_width;
    let mut columns: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut last_row = slice.len_lines() + 1;
    let mut column = 0;

    for range in &sim.selection {
        let head = visual_position(slice, range.head, tab_width);
        let anchor = visual_position(slice, range.anchor, tab_width);
        if head.0 != anchor.0 {
            return Err(SimulatorError::AlignSpansLines);
        }

        column = if head.0 == last_row { column + 1 } else { 0 };
        if column >= columns.len() {
            columns.push(Vec::new());
        }
        columns[column].push((range.from(), head.1));
        last_row = head.0;
    }

    let mut paddings = Vec::with_capacity(sim.selection.len());
    let mut inserted = vec![0; columns.first().map_or(0, Vec::len)];
    let mut total = 0_usize;

    for entries in columns {
        let target = entries
            .iter()
            .enumerate()
            .map(|(row, (_, col))| col + inserted[row])
            .max()
            .unwrap_or(0);

        for (row, (pos, col)) in entries.into_iter().enumerate() {
            let padding = target - (col + inserted[row]);
            if padding == 0 {
                continue;
            }
            inserted[row] += padding;
            total = total.saturating_add(padding);
            paddings.push((pos, padding));
        }
    }

    // Visual columns count tabs wide, so the padding can dwarf the document.
    check_document_len(sim.doc.len_chars().saturating_add(total))?;
    paddings.sort_unstable_by_key(|&(from, _)| from);
    let changes = paddings
        .into_iter()
        .map(|(pos, padding)| (pos, pos, Some(" ".repeat(padding).into())));
    let transaction = Transaction::change(&sim.doc, changes);
    sim.apply_transaction(&transaction)?;
    Ok(())
}

/// Merge ranges that touch each other (Alt-_ command); separate ranges stay separate
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform with the
/// fallible commands that share the registry's function type.
pub fn merge_consecutive_selections<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    sim.selection = sim.selection.clone().merge_consecutive_ranges();
    Ok(())
}

/// Compile the pattern of a confirmed selection prompt, storing its text in the
/// `/` register first, as Helix does, so `n` continues with it.
fn remember_and_compile<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    pattern: &str,
) -> Result<Regex, SimulatorError> {
    sim.registers.set(WriteTarget::SEARCH, pattern.to_string());
    compile_smart_case(pattern)
}

/// Truncate a selection to at most `max` ranges.
///
/// Belt-and-suspenders bound for `select_on_matches`/`split_on_matches`,
/// which loop `find_iter` unbounded and accept no cap parameter themselves.
fn truncate_matches(selection: Selection, max: usize) -> Selection {
    if selection.len() <= max {
        return selection;
    }
    let ranges: Vec<Range> = selection.ranges().iter().take(max).copied().collect();
    Selection::new(ranges.into(), 0)
}

/// Select regex matches within the current selection (s command)
///
/// `pattern` has already been prompt-validated by `RegexPromptPending`
/// (invalid regex cancels the prompt rather than reaching here), but the
/// regex is compiled again here since the dispatch pipeline carries only
/// the raw pattern string, not a compiled `Regex`.
///
/// # Errors
///
/// Returns a [`SimulatorError`] if `pattern` is not a valid regex.
pub(crate) fn select_regex<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    pattern: &str,
) -> Result<(), SimulatorError> {
    let regex = remember_and_compile(sim, pattern)?;
    let slice = sim.doc.slice(..);
    if let Some(new_selection) = select_on_matches(slice, &sim.selection, &regex) {
        sim.set_aligned_selection(truncate_matches(new_selection, MAX_REGEX_SELECTION_MATCHES));
    }
    Ok(())
}

/// Split the current selection on a regex delimiter (S command)
///
/// See [`select_regex`] for why the pattern is compiled here rather than
/// passed through as an already-compiled `Regex`.
///
/// # Errors
///
/// Returns a [`SimulatorError`] if `pattern` is not a valid regex.
pub(crate) fn split_selection<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    pattern: &str,
) -> Result<(), SimulatorError> {
    let regex = remember_and_compile(sim, pattern)?;
    let slice = sim.doc.slice(..);
    let new_selection = split_on_matches(slice, &sim.selection, &regex);
    sim.set_aligned_selection(truncate_matches(new_selection, MAX_REGEX_SELECTION_MATCHES));
    Ok(())
}

/// Bare `K`: the pattern arrives through the `K <pattern>` prompt form
/// ([`keep_selections_regex`]), so reaching the registry handler is a caller bug
///
/// # Errors
///
/// Always returns a [`SimulatorError`]: the bare command needs a pattern from its prompt.
pub(crate) fn keep_selections_matching<M: EditorMode>(
    _sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    Err(SimulatorError::PatternRequired)
}

/// Bare `Alt-K`: see [`keep_selections_matching`]
///
/// # Errors
///
/// Always returns a [`SimulatorError`]: the bare command needs a pattern from its prompt.
pub(crate) fn remove_selections_matching<M: EditorMode>(
    _sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    Err(SimulatorError::PatternRequired)
}

/// Keep the ranges whose text matches `pattern` (`K <pattern>` prompt form)
///
/// # Errors
///
/// Returns a [`SimulatorError`] for an invalid regex, or when no range would remain
/// (Helix reports "no selections remaining"); the selection is left unchanged.
pub(crate) fn keep_selections_regex<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    pattern: &str,
) -> Result<(), SimulatorError> {
    filter_selections_by_regex(sim, pattern, false)
}

/// Remove the ranges whose text matches `pattern` (`Alt-K <pattern>` prompt form)
///
/// See [`keep_selections_regex`] for the error contract.
///
/// # Errors
///
/// Returns a [`SimulatorError`] for an invalid regex, or when no range would remain; see
/// [`keep_selections_regex`].
pub(crate) fn remove_selections_regex<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    pattern: &str,
) -> Result<(), SimulatorError> {
    filter_selections_by_regex(sim, pattern, true)
}

fn filter_selections_by_regex<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    pattern: &str,
    remove: bool,
) -> Result<(), SimulatorError> {
    let regex = remember_and_compile(sim, pattern)?;
    let covered = sim.covered_selection();
    let kept = keep_or_remove_matches(sim.doc.slice(..), &covered, &regex, remove)
        .ok_or(SimulatorError::NoSelections)?;
    sim.set_aligned_selection(kept);
    Ok(())
}

/// Keep only the primary selection (`,` command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn keep_primary_selection<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let range = sim.selection.primary();
    sim.selection = Selection::single(range.anchor, range.head);
    Ok(())
}

/// Make the selection `count` before the primary one primary (`(` command)
///
/// As in `hx`, it wraps to the end only for a count below the number of
/// selections; a larger count leaves the primary as it is.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn rotate_selections_backward<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: NonZeroUsize,
) -> Result<(), SimulatorError> {
    let len = sim.selection.len();
    let steps = len.saturating_sub(count.get()) % len;
    sim.selection
        .set_primary_index((sim.selection.primary_index() + steps) % len);
    Ok(())
}

/// Make the next selection the primary one (`)` command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn rotate_selections_forward<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let next = sim.selection.primary_index() + 1;
    sim.selection.set_primary_index(next % sim.selection.len());
    Ok(())
}

/// Remove the primary selection (`Alt-,` command)
///
/// Like Helix, a lone selection is never removed: the editor must always
/// keep at least one range.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn remove_primary_selection<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    if sim.selection.len() > 1 {
        sim.selection = sim.selection.clone().remove(sim.selection.primary_index());
    }
    Ok(())
}

/// Shrink selection to line bounds (Alt-x command)
///
/// As `hx` `shrink_to_line_bounds`, every range is shrunk on its own: one
/// within a single line is unchanged, and a longer one drops the first and
/// last lines it covers only in part, keeping its direction.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn shrink_to_line_bounds<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let text = sim.doc.slice(..);
    sim.selection = sim.selection.clone().transform(|range| {
        let (start_line, end_line) = range.line_range(text);
        if start_line == end_line {
            return range;
        }
        let line_start = |line: usize| text.line_to_char(line.min(text.len_lines()));
        let mut start = line_start(start_line);
        let mut end = line_start(end_line + 1);
        if start != range.from() {
            start = line_start(start_line + 1);
        }
        if end != range.to() {
            end = line_start(end_line);
        }
        Range::new(start, end).with_direction(range.direction())
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::Language;
    use crate::helix::simulator::{AnyModeSimulator, NormalMode};
    use std::assert_matches;

    /// Every case here was recorded by typing the same keys into `hx` 25.07.1
    fn assert_as_hx(language: Language, cases: &[(&str, &[&str], &str)]) {
        for &(text, keys, expected) in cases {
            let mut sim = AnyModeSimulator::new(text.to_string()).with_language(language);
            for key in keys {
                sim.execute_command(key)
                    .unwrap_or_else(|error| panic!("{text:?} {key}: {error}"));
            }
            assert_eq!(sim.display().content(), expected, "{text:?} {keys:?}");
        }
    }

    #[test]
    fn toggle_comments_wraps_markdown_lines_in_block_tokens() {
        assert_as_hx(
            Language::Md,
            &[
                ("hello\nworld\n", &["Ctrl-c"], "<!-- hello -->\nworld\n"),
                ("hello\nworld\n", &["Ctrl-c", "Ctrl-c"], "hello\nworld\n"),
                (
                    "  a\n\nb\n",
                    &["%", "Ctrl-c"],
                    "  <!-- a -->\n\n<!-- b -->\n",
                ),
                ("  a\n\nb\n", &["%", "Ctrl-c", "Ctrl-c"], "  a\n\nb\n"),
                (
                    "<!-- a -->\nb\n",
                    &["%", "Ctrl-c"],
                    "<!-- a -->\n<!-- b -->\n",
                ),
                ("\nx\n", &["Ctrl-c"], "\nx\n"),
                (
                    "foo foo\nx\n",
                    &["%", "s foo", "Ctrl-c"],
                    "<!-- foo foo -->\nx\n",
                ),
                ("<!-- a a -->\n", &["%", "s a", "Ctrl-c"], "a a\n"),
                ("x <!-- a --> y\n", &["%", "s <.*>", "Ctrl-c"], "x a y\n"),
                (
                    "x foo y\n",
                    &["%", "s foo", "Ctrl-c", "c", "@", "Escape"],
                    "<!-- x @ y -->\n",
                ),
            ],
        );
    }

    #[test]
    fn toggle_comments_leaves_the_selection_where_hx_does() {
        assert_as_hx(
            Language::Md,
            &[
                (
                    "hello\nworld\n",
                    &["l", "l", "Ctrl-c", "i", "@", "Escape"],
                    "<!-- he@llo -->\nworld\n",
                ),
                (
                    "hello\nworld\n",
                    &["x", "Ctrl-c", "a", "@", "Escape"],
                    "<!-- hello -->\n@world\n",
                ),
                (
                    "hello\n",
                    &["v", "l", "Ctrl-c", "l", "i", "@", "Escape"],
                    "<!-- he@llo -->\n",
                ),
                (
                    "aa\nbb\n",
                    &["C", "Ctrl-c", "i", "@", "Escape"],
                    "<!-- @aa -->\n<!-- @bb -->\n",
                ),
            ],
        );
    }

    #[test]
    fn toggle_comments_chooses_between_block_and_line_tokens_in_rust() {
        assert_as_hx(
            Language::Rs,
            &[
                ("    /* a */\n", &["Ctrl-c"], "    a\n"),
                ("/* a\nb */\nc\n", &["x", "x", "Ctrl-c"], "a\nb\nc\n"),
                ("/** d */\n/*! e */\n", &["%", "Ctrl-c"], "d\ne\n"),
                ("/* a */ b /* c */\n", &["Ctrl-c"], "a */ b /* c\n"),
                (
                    "x /* a */ y\n",
                    &["%", "s /\\* a \\*/", "Ctrl-c"],
                    "x a y\n",
                ),
                ("/* a */\nb\n", &["%", "Ctrl-c"], "// /* a */\n// b\n"),
                (
                    "/* a */ b\nc\n",
                    &["%", "s /\\* a \\*/|c", "Ctrl-c"],
                    "// /* a */ b\n// c\n",
                ),
                ("/// d\n", &["Ctrl-c"], "/ d\n"),
                ("/* a */   \n", &["Ctrl-c"], "a   \n"),
            ],
        );
        assert_as_hx(Language::Py, &[("/* a */\n", &["Ctrl-c"], "# /* a */\n")]);
    }

    #[test]
    fn trim_selections_keeps_the_primary_that_is_not_last() {
        assert_as_hx(
            Language::Rs,
            &[
                (
                    "ab\ncd\n",
                    &["j", "Alt-C", "_", ",", "c", "@", "Escape"],
                    "@b\ncd\n",
                ),
                (
                    "  \ncd\nef\n",
                    &["C", "C", "Alt-C", "_", ",", "c", "@", "Escape"],
                    "  \n@d\nef\n",
                ),
            ],
        );
    }

    #[test]
    fn trim_selections_matches_hx() {
        assert_as_hx(
            Language::Rs,
            &[
                ("  aa  \n  bb  \n", &["x", "C", "_", "d"], "    \n    \n"),
                (
                    "fn a() {\n    x\n}\n",
                    &["j", "w", "_", "d"],
                    "fn a() {\n   x\n}\n",
                ),
                ("a\n\nb\n", &["j", "x", "_", "d"], "a\n\n\n"),
                ("a\n   \nb\n", &["j", "x", "_", "d"], "a\n   b\n"),
                ("  hello\n  \nz\n", &["x", "x", "_", "d"], "  \n  \nz\n"),
                ("  ab  \n", &["x", "_", "a", "@", "Escape"], "  ab@  \n"),
                (
                    "  ab  \n",
                    &["x", "Alt-;", "_", "i", "@", "Escape"],
                    "  @ab  \n",
                ),
                (
                    "    ab\n",
                    &["l", "l", "l", "v", "h", "h", "_", "i", "@", "Escape"],
                    " @   ab\n",
                ),
                ("a b\n", &["l", "_", "i", "@", "Escape"], "a@ b\n"),
                (
                    "ab\n  \ncd\n",
                    &["C", "C", "_", "c", "@", "Escape"],
                    "@b\n  \n@d\n",
                ),
                (
                    "ab\ncd\n  \n",
                    &["C", "C", "_", "c", "@", "Escape"],
                    "@b\n@d\n  \n",
                ),
                (
                    "  ab cd\n",
                    &["x", "v", "_", "l", "c", "@", "Escape"],
                    "  @",
                ),
            ],
        );
    }

    #[test]
    fn test_trim_selections_whitespace() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("  hello  ".to_string());

        // Select with whitespace
        sim.selection = Selection::single(0, 9);

        trim_selections(&mut sim).unwrap();

        // Selection should now be just "hello"
        let range = sim.selection.primary();
        assert_eq!(range.from(), 2);
        assert_eq!(range.to(), 7);
    }

    #[test]
    fn test_trim_selections_no_whitespace() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());

        sim.selection = Selection::single(0, 5);

        trim_selections(&mut sim).unwrap();

        // Selection unchanged
        let range = sim.selection.primary();
        assert_eq!(range.from(), 0);
        assert_eq!(range.to(), 5);
    }

    #[test]
    fn test_trim_selections_only_leading() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("   hello".to_string());

        sim.selection = Selection::single(0, 8);

        trim_selections(&mut sim).unwrap();

        let range = sim.selection.primary();
        assert_eq!(range.from(), 3);
        assert_eq!(range.to(), 8);
    }

    #[test]
    fn test_merge_selections() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello world".to_string());

        sim.selection = Selection::single(0, 5);

        merge_selections(&mut sim).unwrap();

        // Selection unchanged for single selection
        let range = sim.selection.primary();
        assert_eq!(range.from(), 0);
        assert_eq!(range.to(), 5);
    }

    #[test]
    fn test_copy_selection_next_line() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("line 1\nline 2\nline 3".to_string());

        // Position at column 2 of line 1
        sim.selection = Selection::point(2);

        copy_selection_next_line(&mut sim).unwrap();

        // Should now have 2 cursors
        assert_eq!(sim.selection.len(), 2);

        // Primary cursor should be at column 2 of line 2 (the new cursor)
        let head = sim.selection.primary().head;
        let line = sim.doc.char_to_line(head);
        let line_start = sim.doc.line_to_char(line);
        let col = head - line_start;

        assert_eq!(line, 1);
        assert_eq!(col, 2);

        // Original cursor should still exist at position 2 (line 0, col 2)
        let ranges: Vec<_> = sim.selection.ranges().iter().collect();
        assert_eq!(ranges[0].head, 2); // Original cursor
        assert_eq!(ranges[1].head, 9); // New cursor at line 2 (7 chars for "line 1\n" + 2)
    }

    #[test]
    fn test_copy_selection_prev_line() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("line 1\nline 2\nline 3".to_string());

        // Position at column 2 of line 2
        let line2_start = sim.doc.line_to_char(1);
        sim.selection = Selection::point(line2_start + 2);

        copy_selection_prev_line(&mut sim).unwrap();

        // Should now have 2 cursors
        assert_eq!(sim.selection.len(), 2);

        // Primary cursor should be at column 2 of line 1 (the new cursor, inserted at beginning)
        let head = sim.selection.primary().head;
        assert_eq!(head, 2);

        // Verify cursor order: new cursor at index 0, original at index 1
        let ranges: Vec<_> = sim.selection.ranges().iter().collect();
        assert_eq!(ranges[0].head, 2); // New cursor at line 0, col 2
        assert_eq!(ranges[1].head, line2_start + 2); // Original cursor at line 1, col 2
    }

    #[test]
    fn test_copy_selection_next_line_at_last() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("line 1\nline 2".to_string());

        // Position at last line
        let line2_start = sim.doc.line_to_char(1);
        sim.selection = Selection::point(line2_start);

        copy_selection_next_line(&mut sim).unwrap();

        // Should stay at same position
        assert_eq!(sim.selection.primary().head, line2_start);
    }

    #[test]
    fn test_copy_selection_prev_line_at_first() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("line 1\nline 2".to_string());

        // Position at first line
        sim.selection = Selection::point(2);

        copy_selection_prev_line(&mut sim).unwrap();

        // Should stay at same position
        assert_eq!(sim.selection.primary().head, 2);
    }

    #[test]
    fn test_toggle_comments_add() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello\nworld".to_string());

        // Select first line
        sim.selection = Selection::single(0, 5);

        toggle_comments(&mut sim).unwrap();

        let content = sim.doc.to_string();
        assert!(content.starts_with("// hello"));
    }

    #[test]
    fn test_toggle_comments_remove() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("// hello\nworld".to_string());

        // Select first line
        sim.selection = Selection::single(0, 8);

        toggle_comments(&mut sim).unwrap();

        let content = sim.doc.to_string();
        assert!(content.starts_with("hello"));
    }

    #[test]
    fn test_split_selection_newlines() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("line 1\nline 2\nline 3".to_string());

        // Select multiple lines (0 to 20 covers all three lines)
        sim.selection = Selection::single(0, 20);

        split_selection_newlines(&mut sim).unwrap();

        // Should create multiple selections, one per line (excluding newlines)
        // "line 1" (0-6), "line 2" (7-13), "line 3" (14-20)
        assert_eq!(sim.selection.len(), 3);

        let ranges: Vec<_> = sim.selection.ranges().iter().collect();
        assert_eq!(ranges[0].from(), 0);
        assert_eq!(ranges[0].to(), 6); // "line 1"
        assert_eq!(ranges[1].from(), 7);
        assert_eq!(ranges[1].to(), 13); // "line 2"
        assert_eq!(ranges[2].from(), 14);
        assert_eq!(ranges[2].to(), 20); // "line 3"
    }

    #[test]
    fn test_trim_preserves_newlines() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("  hello\n  ".to_string());

        sim.selection = Selection::single(0, 10);

        trim_selections(&mut sim).unwrap();

        // Should not trim past newlines
        let range = sim.selection.primary();
        assert!(range.from() >= 2);
    }

    // Edge case tests for improved coverage (I4)

    #[test]
    fn test_toggle_comments_mixed_lines() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("// commented\nuncommented".to_string());

        // Select all lines (string is 24 chars: 12 + 1 newline + 11)
        sim.selection = Selection::single(0, 24);

        toggle_comments(&mut sim).unwrap();

        let content = sim.doc.to_string();
        // Since not all lines are commented, it should add comments to all
        assert!(content.starts_with("// // commented"));
        assert!(content.contains("// uncommented"));
    }

    #[test]
    fn test_toggle_comments_indented_lines() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("    // indented comment".to_string());

        sim.selection = Selection::single(0, 22);

        toggle_comments(&mut sim).unwrap();

        let content = sim.doc.to_string();
        // Should remove the comment while preserving indentation
        assert_eq!(content, "    indented comment");
    }

    #[test]
    fn test_toggle_comments_no_space_after_slashes() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("//no space".to_string());

        sim.selection = Selection::single(0, 10);

        toggle_comments(&mut sim).unwrap();

        let content = sim.doc.to_string();
        // Should remove "//" (without space)
        assert_eq!(content, "no space");
    }

    #[test]
    fn test_copy_selection_next_line_skips_short_lines() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("long line here\nshort\nlong line here".to_string());
        sim.selection = Selection::point(12);

        copy_selection_next_line(&mut sim).unwrap();

        let heads: Vec<_> = sim.selection.ranges().iter().map(|r| r.head).collect();
        assert_eq!(heads, [12, 21 + 12]);
        assert_eq!(sim.selection.primary().head, 21 + 12);
    }

    #[test]
    fn test_copy_selection_next_line_without_a_long_enough_line_changes_nothing() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("long line here\nshort".to_string());
        sim.selection = Selection::point(12);

        copy_selection_next_line(&mut sim).unwrap();

        assert_eq!(sim.selection, Selection::point(12));
    }

    #[test]
    fn test_copy_selection_prev_line_skips_short_lines() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("long line here\nshort\nlong line here".to_string());
        sim.selection = Selection::point(21 + 12);

        copy_selection_prev_line(&mut sim).unwrap();

        let heads: Vec<_> = sim.selection.ranges().iter().map(|r| r.head).collect();
        assert_eq!(heads, [12, 21 + 12]);
        assert_eq!(sim.selection.primary().head, 12);
    }

    #[test]
    fn test_trim_selections_empty_selection() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());

        // Empty selection (point)
        sim.selection = Selection::point(2);

        trim_selections(&mut sim).unwrap();

        // Should be no-op for empty selection
        assert_eq!(sim.selection.primary().head, 2);
    }

    #[test]
    fn test_trim_selections_all_whitespace() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("     ".to_string());

        sim.selection = Selection::single(0, 5);

        trim_selections(&mut sim).unwrap();

        // Should collapse to a point since all whitespace
        let range = sim.selection.primary();
        assert_eq!(range.from(), range.to());
    }

    #[test]
    fn test_merge_selections_empty() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());

        // Point selection
        sim.selection = Selection::point(2);

        merge_selections(&mut sim).unwrap();

        // Should remain a point
        let range = sim.selection.primary();
        assert_eq!(range.from(), 2);
        assert_eq!(range.to(), 2);
    }

    #[test]
    fn test_split_selection_newlines_single_line() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("single line".to_string());

        sim.selection = Selection::single(0, 11);

        split_selection_newlines(&mut sim).unwrap();

        // Should be no-op for single line
        // Selection should remain unchanged
        let range = sim.selection.primary();
        assert_eq!(range.from(), 0);
        assert_eq!(range.to(), 11);
    }

    #[test]
    fn test_toggle_comments_single_line_selection() {
        // Test commenting a single line
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello world".to_string());

        sim.selection = Selection::single(0, 11);

        toggle_comments(&mut sim).unwrap();

        let content = sim.doc.to_string();
        assert_eq!(content, "// hello world");
    }

    #[test]
    fn test_copy_selection_handles_last_line_without_newline() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("line 1\nlast".to_string());

        // Position on first line
        sim.selection = Selection::point(2);

        copy_selection_next_line(&mut sim).unwrap();

        // Should move to second line (last line, no trailing newline)
        let head = sim.selection.primary().head;
        let line = sim.doc.char_to_line(head);
        assert_eq!(line, 1);
    }

    #[test]
    fn test_keep_primary_selection() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello world".to_string());

        // Set a selection
        sim.selection = Selection::point(5);

        // For single selection, this is a no-op
        keep_primary_selection(&mut sim).unwrap();

        // Selection should be unchanged
        assert_eq!(sim.selection.primary().head, 5);
    }

    #[test]
    fn test_remove_primary_selection() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello world".to_string());

        // Set a selection
        sim.selection = Selection::point(3);

        // For single selection, this is a no-op (can't remove the only cursor)
        remove_primary_selection(&mut sim).unwrap();

        // Selection should be unchanged
        assert_eq!(sim.selection.primary().head, 3);
    }

    #[test]
    fn shrink_to_line_bounds_shrinks_every_range_like_hx() {
        // "ab\ncd\nef\n": lines start at 0, 3 and 6
        for (before, after) in [
            ((1, 1), (1, 1)),
            ((3, 6), (3, 6)),
            ((1, 7), (3, 6)),
            ((7, 1), (6, 3)),
            ((0, 7), (0, 6)),
            ((1, 9), (3, 9)),
            ((1, 4), (3, 3)),
        ] {
            let mut sim: HelixSimulator<NormalMode> =
                HelixSimulator::new("ab\ncd\nef\n".to_string());
            sim.selection = Selection::single(before.0, before.1);

            shrink_to_line_bounds(&mut sim).unwrap();

            let range = sim.selection.primary();
            assert_eq!((range.anchor, range.head), after, "{before:?}");
        }
    }

    // Multi-cursor creation tests (Issue #141 Phase 5)

    #[test]
    fn test_copy_selection_next_creates_multi_cursor() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("line 1\nline 2\nline 3".to_string());

        // Start at position 2 (column 2 of line 0)
        sim.selection = Selection::point(2);
        assert_eq!(sim.selection.len(), 1);

        // First C: creates cursor on line 1
        copy_selection_next_line(&mut sim).unwrap();
        assert_eq!(sim.selection.len(), 2);

        // Second C: creates cursor on line 2
        copy_selection_next_line(&mut sim).unwrap();
        assert_eq!(sim.selection.len(), 3);

        // Verify all cursor positions
        let ranges: Vec<_> = sim.selection.ranges().iter().collect();
        assert_eq!(ranges[0].head, 2); // Line 0, col 2
        assert_eq!(ranges[1].head, 9); // Line 1, col 2 (7 chars for "line 1\n" + 2)
        assert_eq!(ranges[2].head, 16); // Line 2, col 2 (14 chars for first two lines + 2)
    }

    #[test]
    fn test_copy_selection_prev_creates_multi_cursor() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("line 1\nline 2\nline 3".to_string());

        // Start at line 2, column 2 (position 16)
        sim.selection = Selection::point(16);
        assert_eq!(sim.selection.len(), 1);

        // First Alt-C: creates cursor on line 1
        copy_selection_prev_line(&mut sim).unwrap();
        assert_eq!(sim.selection.len(), 2);

        // Second Alt-C: creates cursor on line 0
        copy_selection_prev_line(&mut sim).unwrap();
        assert_eq!(sim.selection.len(), 3);

        // Verify all cursor positions (new cursors inserted at beginning)
        let ranges: Vec<_> = sim.selection.ranges().iter().collect();
        assert_eq!(ranges[0].head, 2); // Line 0, col 2 (most recent)
        assert_eq!(ranges[1].head, 9); // Line 1, col 2
        assert_eq!(ranges[2].head, 16); // Line 2, col 2 (original)
    }

    #[test]
    fn test_copy_selection_with_existing_multi_cursor() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("a\nb\nc\nd".to_string());

        // Start with 2 cursors at lines 0 and 1
        let ranges = vec![Range::point(0), Range::point(2)];
        sim.selection = Selection::new(ranges.into(), 1); // Primary at index 1 (line 1)

        assert_eq!(sim.selection.len(), 2);

        // C from primary cursor (at line 1) should add cursor at line 2
        copy_selection_next_line(&mut sim).unwrap();

        // Now should have 3 cursors
        assert_eq!(sim.selection.len(), 3);

        let ranges: Vec<_> = sim.selection.ranges().iter().collect();
        assert_eq!(ranges[0].head, 0); // Line 0
        assert_eq!(ranges[1].head, 2); // Line 1
        assert_eq!(ranges[2].head, 4); // Line 2 (new cursor)
    }

    #[test]
    fn test_copy_selection_skips_short_lines_on_every_copy() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new(
            "long line here\nshort\nlong line here\ntiny\nlong line here".to_string(),
        );
        sim.selection = Selection::point(10);

        copy_selection_next_line(&mut sim).unwrap();
        copy_selection_next_line(&mut sim).unwrap();

        let heads: Vec<_> = sim.selection.ranges().iter().map(|r| r.head).collect();
        assert_eq!(heads, [10, 21 + 10, 41 + 10]);
    }

    // Regex selection tests (s / S commands)

    #[test]
    fn test_select_regex_matches_within_selection() {
        let mut sim: HelixSimulator<NormalMode> =
            HelixSimulator::new("foo bar foo baz foo".to_string());
        sim.selection = Selection::single(0, 19);

        select_regex(&mut sim, "foo").unwrap();

        let ranges: Vec<_> = sim.selection.ranges().iter().collect();
        assert_eq!(ranges.len(), 3);
        assert_eq!((ranges[0].from(), ranges[0].to()), (0, 3));
        assert_eq!((ranges[1].from(), ranges[1].to()), (8, 11));
        assert_eq!((ranges[2].from(), ranges[2].to()), (16, 19));
    }

    #[test]
    fn test_select_regex_no_match_leaves_selection_unchanged() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello world".to_string());
        sim.selection = Selection::single(0, 11);

        select_regex(&mut sim, "zzz").unwrap();

        // No matches -> `select_on_matches` returns None -> selection untouched.
        let range = sim.selection.primary();
        assert_eq!((range.from(), range.to()), (0, 11));
    }

    #[test]
    fn test_select_regex_invalid_pattern_errors() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("hello".to_string());
        sim.selection = Selection::single(0, 5);

        assert_matches!(
            select_regex(&mut sim, "("),
            Err(SimulatorError::InvalidRegex(_))
        );
    }

    fn ranges_of(sim: &HelixSimulator<NormalMode>) -> Vec<(usize, usize)> {
        sim.selection
            .ranges()
            .iter()
            .map(|r| (r.from(), r.to()))
            .collect()
    }

    #[test]
    fn select_regex_is_case_insensitive_for_lowercase_patterns() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("Foo foo".to_string());
        sim.selection = Selection::single(0, 7);
        select_regex(&mut sim, "foo").unwrap();
        assert_eq!(ranges_of(&sim), vec![(0, 3), (4, 7)]);
    }

    #[test]
    fn select_regex_is_case_sensitive_with_an_uppercase_character() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("Foo foo".to_string());
        sim.selection = Selection::single(0, 7);
        select_regex(&mut sim, "Foo").unwrap();
        assert_eq!(ranges_of(&sim), vec![(0, 3)]);
    }

    #[test]
    fn uppercase_escape_makes_select_regex_case_sensitive() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("ab aB".to_string());
        sim.selection = Selection::single(0, 5);
        select_regex(&mut sim, r"\Sb").unwrap();
        assert_eq!(ranges_of(&sim), vec![(0, 2)]);
    }

    #[test]
    fn split_selection_applies_smart_case() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("aXbxc".to_string());
        sim.selection = Selection::single(0, 5);
        split_selection(&mut sim, "x").unwrap();
        assert_eq!(ranges_of(&sim), vec![(0, 1), (2, 3), (4, 5)]);

        sim.selection = Selection::single(0, 5);
        split_selection(&mut sim, "X").unwrap();
        assert_eq!(ranges_of(&sim), vec![(0, 1), (2, 5)]);
    }

    #[test]
    fn keep_and_remove_selections_apply_smart_case() {
        let ranges = vec![Range::new(0, 3), Range::new(4, 7)];
        let doc = "Foo foo";

        let mut keep: HelixSimulator<NormalMode> = HelixSimulator::new(doc.to_string());
        keep.selection = Selection::new(ranges.clone().into(), 0);
        keep_selections_regex(&mut keep, "foo").unwrap();
        assert_eq!(ranges_of(&keep), vec![(0, 3), (4, 7)]);

        let mut keep_exact: HelixSimulator<NormalMode> = HelixSimulator::new(doc.to_string());
        keep_exact.selection = Selection::new(ranges.clone().into(), 0);
        keep_selections_regex(&mut keep_exact, "Foo").unwrap();
        assert_eq!(ranges_of(&keep_exact), vec![(0, 3)]);

        let mut remove: HelixSimulator<NormalMode> = HelixSimulator::new(doc.to_string());
        remove.selection = Selection::new(ranges.into(), 0);
        remove_selections_regex(&mut remove, "Foo").unwrap();
        assert_eq!(ranges_of(&remove), vec![(4, 7)]);
    }

    #[test]
    fn test_split_selection_on_regex_delimiter() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("foo,bar,baz".to_string());
        sim.selection = Selection::single(0, 11);

        split_selection(&mut sim, ",").unwrap();

        let ranges: Vec<_> = sim.selection.ranges().iter().collect();
        assert_eq!(ranges.len(), 3);
        assert_eq!((ranges[0].from(), ranges[0].to()), (0, 3));
        assert_eq!((ranges[1].from(), ranges[1].to()), (4, 7));
        assert_eq!((ranges[2].from(), ranges[2].to()), (8, 11));
    }

    #[test]
    fn test_split_selection_invalid_pattern_errors() {
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new("a,b,c".to_string());
        sim.selection = Selection::single(0, 5);

        assert_matches!(
            split_selection(&mut sim, "["),
            Err(SimulatorError::InvalidRegex(_))
        );
    }

    #[test]
    fn test_select_regex_truncates_to_max_matches() {
        // One match per character (empty-selection edge cases aside), so a
        // long run of "a"s produces far more matches than the cap.
        let content = "a".repeat(MAX_REGEX_SELECTION_MATCHES + 50);
        let len = content.chars().count();
        let mut sim: HelixSimulator<NormalMode> = HelixSimulator::new(content);
        sim.selection = Selection::single(0, len);

        select_regex(&mut sim, "a").unwrap();

        assert_eq!(sim.selection.len(), MAX_REGEX_SELECTION_MATCHES);
    }

    proptest::proptest! {
        #[test]
        fn the_ascii_column_equals_the_grapheme_walk(
            // Long ASCII lines, and lines that leave ASCII
            text in proptest::prop_oneof!["[a \t\n]{0,200}", "[a \t\r\n\u{e9}\u{301}\u{1f600}]{0,200}"],
            tab in proptest::sample::select(vec![TabWidth::TWO, TabWidth::FOUR]),
        ) {
            let rope = Rope::from(text.repeat(8));
            let slice = rope.slice(..);
            for pos in (0..=slice.len_chars()).step_by(7) {
                let (row, col) = visual_position(slice, pos, tab);
                let at = ensure_grapheme_boundary_prev(slice, pos);
                let prefix = slice.slice(slice.line_to_char(row)..at);
                proptest::prop_assert_eq!(col, grapheme_columns(prefix, tab), "{}", pos);
            }
        }
    }
}
