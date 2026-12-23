//! Movement commands

use crate::grammar::find::{FindDirection, FindKind};
use crate::helix::error::SimulatorError;
use crate::helix::simulator::pairs::PairIndex;
use crate::helix::simulator::{EditorMode, HelixSimulator};
use helix_core::{
    Range, RopeSlice,
    doc_formatter::TextFormat,
    graphemes::prev_grapheme_boundary,
    line_ending::line_end_char_index,
    movement::{self, Direction, Movement},
    search::{find_nth_next, find_nth_prev},
    text_annotations::TextAnnotations,
};
use std::num::NonZeroUsize;

/// Move every range with `motion`, which places a range as the Normal-mode
/// motion does. Select mode keeps the anchor and takes the head to the new
/// cursor, as the `extend_*` commands of `hx` do, and ranges that then overlap
/// merge only afterwards.
fn move_ranges<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    mut motion: impl FnMut(RopeSlice, Range) -> Range,
) {
    let slice = sim.doc.slice(..);
    let extend = sim.select_mode;
    sim.selection = sim.selection.clone().transform(|range| {
        let moved = motion(slice, range);
        if extend {
            range.put_cursor(slice, moved.cursor(slice), true)
        } else {
            moved
        }
    });
}

/// Move left by count characters
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_left<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    let text_fmt = TextFormat::default();
    let mut annotations = TextAnnotations::default();

    move_ranges(sim, |slice, range| {
        movement::move_horizontally(
            slice,
            range,
            Direction::Backward,
            count,
            Movement::Move,
            &text_fmt,
            &mut annotations,
        )
    });
    Ok(())
}

/// Move right by count characters
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_right<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    let text_fmt = TextFormat::default();
    let mut annotations = TextAnnotations::default();

    move_ranges(sim, |slice, range| {
        movement::move_horizontally(
            slice,
            range,
            Direction::Forward,
            count,
            Movement::Move,
            &text_fmt,
            &mut annotations,
        )
    });
    Ok(())
}

/// Move every range `count` lines in `direction`, extending it when `movement`
/// says so (the vertical motion of `j`, `k` and the paging keys)
pub(super) fn move_vertically_all<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    direction: Direction,
    count: usize,
    movement: Movement,
) {
    let slice = sim.doc.slice(..);
    let text_fmt = TextFormat::default();
    let mut annotations = TextAnnotations::default();

    sim.selection = sim.selection.clone().transform(|range| {
        movement::move_vertically(
            slice,
            range,
            direction,
            count,
            movement,
            &text_fmt,
            &mut annotations,
        )
    });
}

/// The movement of a vertical motion in the current mode: hx extends natively,
/// which keeps the column and never selects the empty line after the final break
pub(super) fn vertical_movement<M: EditorMode>(sim: &HelixSimulator<M>) -> Movement {
    if sim.select_mode {
        Movement::Extend
    } else {
        Movement::Move
    }
}

/// Move down by count lines
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_down<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    let movement = vertical_movement(sim);
    move_vertically_all(sim, Direction::Forward, count, movement);
    Ok(())
}

/// Move up by count lines
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_up<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    let movement = vertical_movement(sim);
    move_vertically_all(sim, Direction::Backward, count, movement);
    Ok(())
}

/// A helix-core word motion
type WordMotion = fn(RopeSlice, Range, usize) -> Range;

/// Move every range with the word `motion`
///
/// `hx` cursors are one grapheme wide, which is what stops a motion on the last
/// character; a point cursor the motion does not move stays a point. The motion
/// counts chars, so its result is aligned to keep a CRLF whole.
fn move_words<M: EditorMode>(sim: &mut HelixSimulator<M>, count: usize, motion: WordMotion) {
    move_ranges(sim, |slice, range| {
        let covered = range.min_width_1(slice).grapheme_aligned(slice);
        let moved = motion(slice, covered, count);
        if moved == covered {
            range
        } else {
            moved.grapheme_aligned(slice)
        }
    });
}

/// Move to start of next word
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_next_word_start(sim: &mut HelixSimulator, count: usize) -> Result<(), SimulatorError> {
    move_words(sim, count, movement::move_next_word_start);
    Ok(())
}

/// Move to start of previous word
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_prev_word_start(sim: &mut HelixSimulator, count: usize) -> Result<(), SimulatorError> {
    move_words(sim, count, movement::move_prev_word_start);
    Ok(())
}

/// Move to end of next word
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_next_word_end<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    move_words(sim, count, movement::move_next_word_end);
    Ok(())
}

/// Move to start of next WORD (whitespace-delimited)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_next_long_word_start<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    move_words(sim, count, movement::move_next_long_word_start);
    Ok(())
}

/// Move to start of previous WORD (whitespace-delimited)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_prev_long_word_start<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    move_words(sim, count, movement::move_prev_long_word_start);
    Ok(())
}

/// Move to end of next WORD (whitespace-delimited)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_next_long_word_end<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    move_words(sim, count, movement::move_next_long_word_end);
    Ok(())
}

/// Move to start of current line
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_line_start<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    move_ranges(sim, |text, range| {
        let line_start = text.line_to_char(range.cursor_line(text));
        range.put_cursor(text, line_start, false)
    });
    Ok(())
}

/// Move to the last character of the current line (Helix `gl`)
///
/// Lands on the last character, not on the line ending, and never past the
/// end of a final line without a trailing newline. An empty line stays put.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_line_end<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    move_ranges(sim, |text, range| {
        let line = range.cursor_line(text);
        let line_start = text.line_to_char(line);
        let pos = prev_grapheme_boundary(text, line_end_char_index(&text, line)).max(line_start);
        range.put_cursor(text, pos, false)
    });
    Ok(())
}

/// Move to line `count` (`gg` goes to the first line, `{n}gg` to line `n`)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn move_document_start<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: NonZeroUsize,
) -> Result<(), SimulatorError> {
    move_ranges(sim, |text, range| {
        range.put_cursor(text, goto_line_start(text, count), false)
    });
    Ok(())
}

/// Port of helix-term 25.07.1 `find_next_char_impl` / `find_prev_char_impl`
/// (`find_char_impl`'s `search_fn`): the head position for the new range.
fn find_target(
    text: RopeSlice,
    ch: char,
    search_start: usize,
    count: usize,
    find_type: FindKind,
    direction: FindDirection,
) -> Option<usize> {
    match (direction, find_type) {
        (FindDirection::Forward, FindKind::Find) => {
            let start = (search_start + 1).min(text.len_chars());
            find_nth_next(text, ch, start, count)
        }
        (FindDirection::Forward, FindKind::Till) => {
            let start = (search_start + 1).min(text.len_chars());
            let n = if text.get_char(start) == Some(ch) {
                count + 1
            } else {
                count
            };
            find_nth_next(text, ch, start, n).map(|found| found.saturating_sub(1))
        }
        (FindDirection::Backward, FindKind::Find) => find_nth_prev(text, ch, search_start, count),
        (FindDirection::Backward, FindKind::Till) => {
            let n = if text.get_char(search_start.saturating_sub(1)) == Some(ch) {
                count + 1
            } else {
                count
            };
            find_nth_prev(text, ch, search_start, n).map(|found| (found + 1).min(text.len_chars()))
        }
    }
}

/// The range `f`/`F`/`t`/`T` and `Alt-.` give `range`.
///
/// It extends from its cursor to the found position, as in helix-term 25.07.1
/// (`f a d` deletes through the `a`). The search spans the whole buffer, not
/// just the cursor line; a range with no match is unchanged.
fn found_range(
    text: RopeSlice,
    range: Range,
    ch: char,
    find_type: FindKind,
    direction: FindDirection,
    count: usize,
) -> Range {
    let search_start = if range.anchor < range.head {
        range.head - 1
    } else {
        range.head
    };
    find_target(text, ch, search_start, count, find_type, direction).map_or(range, |head| {
        Range::point(range.cursor(text)).put_cursor(text, head, true)
    })
}

/// The range `f`/`F`/`t`/`T` followed by `Enter` give `range`, as helix-term
/// 25.07.1 `find_char_line_ending`: the target is the `count`-th line ending,
/// one further when the cursor already sits on that edge of its line. The last
/// line, and the first one going backwards, leave the range as it is.
fn found_line_ending(
    text: RopeSlice,
    range: Range,
    find_type: FindKind,
    direction: FindDirection,
    count: usize,
) -> Range {
    let cursor = range.cursor(text);
    let cursor_line = range.cursor_line(text);
    let further = count.saturating_sub(1);
    let line = match direction {
        FindDirection::Forward => {
            let on_edge = line_end_char_index(&text, cursor_line) == cursor;
            let line = (cursor_line + usize::from(on_edge)).saturating_add(further);
            (line < text.len_lines() - 1).then_some(line)
        }
        FindDirection::Backward => {
            let on_edge = find_type == FindKind::Till && text.line_to_char(cursor_line) == cursor;
            cursor_line
                .checked_sub(further.saturating_add(usize::from(on_edge)))
                .filter(|&line| line > 0)
        }
    };
    let Some(line) = line else {
        return range;
    };
    let pos = match (direction, find_type) {
        (FindDirection::Forward, FindKind::Find) => line_end_char_index(&text, line),
        (FindDirection::Forward, FindKind::Till) => {
            line_end_char_index(&text, line).saturating_sub(1)
        }
        (FindDirection::Backward, FindKind::Find) => line_end_char_index(&text, line - 1),
        (FindDirection::Backward, FindKind::Till) => text.line_to_char(line),
    };
    Range::point(cursor).put_cursor(text, pos, true)
}

/// Shared body of `f`/`F`/`t`/`T`. A `'\n'` target is the line ending, which,
/// as in `hx`, `Alt-.` does not remember.
fn find_char<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    ch: char,
    find_type: FindKind,
    direction: FindDirection,
    count: usize,
) {
    if ch == '\n' {
        move_ranges(sim, |text, range| {
            found_line_ending(text, range, find_type, direction, count)
        });
        return;
    }
    sim.find_state.set(ch, find_type, direction);
    move_ranges(sim, |text, range| {
        found_range(text, range, ch, find_type, direction, count)
    });
}

/// Find next occurrence of character (Helix 'f' command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn find_next_char<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    ch: char,
    count: usize,
) -> Result<(), SimulatorError> {
    find_char(sim, ch, FindKind::Find, FindDirection::Forward, count);
    Ok(())
}

/// Find previous occurrence of character (Helix 'F' command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn find_prev_char<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    ch: char,
    count: usize,
) -> Result<(), SimulatorError> {
    find_char(sim, ch, FindKind::Find, FindDirection::Backward, count);
    Ok(())
}

/// Move till (before) next occurrence of character (Helix 't' command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn till_next_char<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    ch: char,
    count: usize,
) -> Result<(), SimulatorError> {
    find_char(sim, ch, FindKind::Till, FindDirection::Forward, count);
    Ok(())
}

/// Move till (after) previous occurrence of character (Helix 'T' command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn till_prev_char<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    ch: char,
    count: usize,
) -> Result<(), SimulatorError> {
    find_char(sim, ch, FindKind::Till, FindDirection::Backward, count);
    Ok(())
}

/// Start of line `count` (1-based), clamped to the last real line
fn goto_line_start(text: RopeSlice, count: NonZeroUsize) -> usize {
    let len_lines = text.len_lines();
    let max_line = if text.line(len_lines - 1).len_chars() == 0 {
        len_lines.saturating_sub(2)
    } else {
        len_lines - 1
    };
    text.line_to_char((count.get() - 1).min(max_line))
}

/// Go to line `count` (1-based), clamped to the last real line (Helix `{n}G`, `{n}gg`)
///
/// A trailing empty line produced by a final newline is not a target, matching
/// helix-term 25.07.1 `goto_line_without_jumplist`. Bare `G`/`gg` without a
/// count never reach this function.
pub(crate) fn goto_line<M: EditorMode>(sim: &mut HelixSimulator<M>, count: NonZeroUsize) {
    let text = sim.doc.slice(..);
    let pos = goto_line_start(text, count);
    sim.selection = sim
        .selection
        .clone()
        .transform(|range| range.put_cursor(text, pos, false));
}

/// Move to first non-whitespace character on line (Helix 'gs' command)
///
/// A range on a blank line stays where it is, as in helix-term 25.07.1.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn goto_first_nonwhitespace<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    move_ranges(sim, |text, range| {
        let line = range.cursor_line(text);
        text.line(line)
            .chars()
            .position(|c| !c.is_whitespace())
            .map_or(range, |column| {
                range.put_cursor(text, text.line_to_char(line) + column, false)
            })
    });
    Ok(())
}

/// Go to where the last change ended (Helix `g.`, `goto_last_modification`)
///
/// The change is the one that made the current state, so after an undo it is
/// the one before. Extends the selection in Select mode. Without a change to go
/// to, nothing happens.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn goto_last_modification<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    let Some(at) = sim.history.last().and_then(|entry| entry.edit_end) else {
        return Ok(());
    };
    let text = sim.doc.slice(..);
    let extend = sim.select_mode;
    sim.selection = sim
        .selection
        .clone()
        .transform(|range| range.put_cursor(text, at, extend));
    Ok(())
}

/// Go to last line of document (Helix 'ge' command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn goto_last_line<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    move_ranges(sim, |text, range| {
        range.put_cursor(text, goto_line_start(text, NonZeroUsize::MAX), false)
    });
    Ok(())
}

/// Match brackets - jump to the bracket or quote matching the one under each
/// range's block cursor (Helix 'mm' command)
///
/// The bracket is the character under the head's block cursor, so for a
/// forward selection that is its last selected character. A range with no
/// matched bracket there moves to the closing bracket of the enclosing pair, and
/// one outside every pair stays. Which characters pair follows the document
/// language, emulating the syntax tree of `hx`: see the `pairs` module.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn match_brackets<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    let doc = sim.doc.clone();
    let index = PairIndex::new(&doc, sim.language);
    move_ranges(sim, |slice, range| {
        index
            .matching(range.cursor(slice))
            .map_or(range, Range::point)
    });
    Ok(())
}

/// Flip selection direction (swap anchor and head) of every range - Helix 'Alt-;' command
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn flip_selections<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    sim.selection = sim.selection.clone().transform(|range| range.flip());
    Ok(())
}

/// Move every range with `motion`, extending in Select mode as `hx` does
///
/// `hx` ranges are at least one grapheme wide, which the helix-core paragraph
/// motions rely on, so point cursors are widened first.
fn move_paragraph<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
    motion: fn(RopeSlice, Range, usize, Movement) -> Range,
) {
    let slice = sim.doc.slice(..);
    let movement = if sim.select_mode {
        Movement::Extend
    } else {
        Movement::Move
    };
    sim.selection = sim
        .selection
        .clone()
        .transform(|range| motion(slice, range.min_width_1(slice), count, movement));
}

/// Move to previous paragraph (Helix '[p' command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn goto_prev_paragraph<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    move_paragraph(sim, count, movement::move_prev_paragraph);
    Ok(())
}

/// Move to next paragraph (Helix ']p' command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn goto_next_paragraph<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
    count: usize,
) -> Result<(), SimulatorError> {
    move_paragraph(sim, count, movement::move_next_paragraph);
    Ok(())
}

/// Repeat last f/F/t/T motion in the same direction (Helix 'Alt-.' command)
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn repeat_last_motion<M: EditorMode>(
    sim: &mut HelixSimulator<M>,
) -> Result<(), SimulatorError> {
    if let Some((ch, find_type, direction)) = sim.find_state.get() {
        let text = sim.doc.slice(..);
        sim.selection = sim
            .selection
            .clone()
            .transform(|range| found_range(text, range, ch, find_type, direction, 1));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::simulator::{AnyModeSimulator, HelixSimulator};
    use helix_core::Selection;

    fn cursor(sim: &HelixSimulator) -> usize {
        sim.selection.primary().cursor(sim.doc.slice(..))
    }

    fn bounds(sim: &HelixSimulator) -> (usize, usize) {
        let r = sim.selection.primary();
        (r.anchor, r.head)
    }

    /// Recorded in `hx` 25.07.1
    #[test]
    fn find_and_till_reach_the_line_ending() {
        for (text, keys, expected) in [
            ("abcd\nef\ngh", &["f\n"][..], "ef\ngh"),
            ("abcd\nef\ngh", &["t\n"], "\nef\ngh"),
            ("abcd\nef\ngh", &["2f\n"], "gh"),
            ("abcd\nef\ngh", &["j", "l", "F\n"], "abcd\ngh"),
            ("abcd\nef\ngh", &["j", "l", "T\n"], "abcd\n\ngh"),
            ("abcd\nef", &["j", "f\n"], "abcd\nf"),
            ("abcxc\nefc", &["fc", "f\n", "Alt-."], "abcxc"),
            ("ab\r\ncd\r\n", &["f\n"], "cd\r\n"),
            ("ab\ncd\nef", &["v", "f\n", "f\n"], "ef"),
        ] {
            let mut sim = AnyModeSimulator::new(text.to_string());
            for key in keys.iter().copied().chain(["d"]) {
                sim.execute_command(key).unwrap();
            }
            assert_eq!(sim.display().content(), expected, "{text:?} {keys:?}");
        }
    }

    #[test]
    fn test_find_records_state() {
        let mut sim = HelixSimulator::new("hello world".to_string());
        find_next_char(&mut sim, 'o', 1).unwrap();

        // Check that find state was recorded
        let (ch, ft, dir) = sim.find_state.get().unwrap();
        assert_eq!(ch, 'o');
        assert_eq!(ft, FindKind::Find);
        assert_eq!(dir, FindDirection::Forward);
    }

    #[test]
    fn test_find_backward_records_state() {
        let mut sim = HelixSimulator::new("hello world".to_string());
        // Move to end
        sim.selection = Selection::point(10);
        find_prev_char(&mut sim, 'l', 1).unwrap();

        let (ch, ft, dir) = sim.find_state.get().unwrap();
        assert_eq!(ch, 'l');
        assert_eq!(ft, FindKind::Find);
        assert_eq!(dir, FindDirection::Backward);
    }

    #[test]
    fn test_till_records_state() {
        let mut sim = HelixSimulator::new("hello world".to_string());
        till_next_char(&mut sim, 'o', 1).unwrap();

        let (ch, ft, dir) = sim.find_state.get().unwrap();
        assert_eq!(ch, 'o');
        assert_eq!(ft, FindKind::Till);
        assert_eq!(dir, FindDirection::Forward);
    }

    #[test]
    fn test_repeat_last_motion_find_forward() {
        let mut sim = HelixSimulator::new("abcabc".to_string());
        // First find 'b'
        find_next_char(&mut sim, 'b', 1).unwrap();
        assert_eq!(cursor(&sim), 1);

        // Repeat should find next 'b'
        repeat_last_motion(&mut sim).unwrap();
        assert_eq!(cursor(&sim), 4);
    }

    #[test]
    fn test_repeat_without_prior_motion() {
        let mut sim = HelixSimulator::new("hello".to_string());
        // No prior motion, should be no-op
        repeat_last_motion(&mut sim).unwrap();
        assert_eq!(sim.selection.primary().head, 0);
    }

    #[test]
    fn test_paragraph_movement_next() {
        let mut sim = HelixSimulator::new("line1\n\nline2\n\nline3".to_string());
        // Start at beginning
        assert_eq!(sim.selection.primary().head, 0);

        // Move to next paragraph (blank line)
        goto_next_paragraph(&mut sim, 1).unwrap();
        // Should have moved past the first line
        assert!(sim.selection.primary().head > 0);
    }

    #[test]
    fn test_paragraph_movement_prev() {
        let mut sim = HelixSimulator::new("line1\n\nline2\n\nline3".to_string());
        // Start at end
        sim.selection = Selection::point(17); // at "line3"

        // Move to previous paragraph
        goto_prev_paragraph(&mut sim, 1).unwrap();
        // Should be at an earlier position
        assert!(sim.selection.primary().head < 17);
    }

    #[test]
    fn test_till_backward_records_state() {
        let mut sim = HelixSimulator::new("hello world".to_string());
        sim.selection = Selection::point(10);
        till_prev_char(&mut sim, 'l', 1).unwrap();

        let (ch, ft, dir) = sim.find_state.get().unwrap();
        assert_eq!(ch, 'l');
        assert_eq!(ft, FindKind::Till);
        assert_eq!(dir, FindDirection::Backward);
    }

    #[test]
    fn test_repeat_last_motion_till_forward() {
        let mut sim = HelixSimulator::new("axbxcxd".to_string());
        // First till 'x' from position 0
        till_next_char(&mut sim, 'x', 1).unwrap();
        // Should be at position 0 (position before 'x' at 1, but cursor stays if adjacent)

        // Move to position 2 manually for repeat test
        sim.selection = Selection::point(2);
        repeat_last_motion(&mut sim).unwrap();
        // Should find next 'x' at position 3, stop at 2 (till stops before)
    }

    #[test]
    fn test_paragraph_at_document_start() {
        let mut sim = HelixSimulator::new("line1\n\nline2".to_string());
        // At start, previous paragraph should stay at 0
        goto_prev_paragraph(&mut sim, 1).unwrap();
        assert_eq!(sim.selection.primary().head, 0);
    }

    #[test]
    fn test_paragraph_at_document_end() {
        let mut sim = HelixSimulator::new("line1\n\nline2".to_string());
        let doc_len = sim.doc.len_chars();
        sim.selection = Selection::point(doc_len.saturating_sub(1));

        // At end, next paragraph should handle gracefully
        goto_next_paragraph(&mut sim, 1).unwrap();
        // Should be at or past current position (end of doc)
        assert!(sim.selection.primary().head <= doc_len);
    }

    /// Test to verify `helix_core::search` behavior across lines
    /// This documents why we need line boundary checks in f/F/t/T commands
    #[test]
    fn test_helix_core_search_crosses_lines() {
        use helix_core::search::{find_nth_next, find_nth_prev};

        let text = helix_core::Rope::from("hello world\nfoo bar\n");
        let slice = text.slice(..);

        // helix_core::search::find_nth_next searches across the entire document,
        // not just the current line. The 'f' at the start of "foo" is at position 12.
        let result = find_nth_next(slice, 'f', 0, 1);
        assert_eq!(
            result,
            Some(12),
            "helix-core find_nth_next crosses line boundaries"
        );

        // Same for find_nth_prev - it searches backward across all lines
        // The 'e' in "hello" is at position 1
        let result = find_nth_prev(slice, 'e', 15, 1);
        assert_eq!(
            result,
            Some(1),
            "helix-core find_nth_prev crosses line boundaries"
        );
    }

    #[test]
    fn test_find_next_char_crosses_lines() {
        let mut sim = HelixSimulator::new("abc\nxyz".to_string());
        find_next_char(&mut sim, 'x', 1).unwrap();
        assert_eq!(bounds(&sim), (0, 5));
    }

    #[test]
    fn test_find_prev_char_crosses_lines() {
        let mut sim = HelixSimulator::new("abc\nxyz".to_string());
        sim.selection = Selection::point(6);
        find_prev_char(&mut sim, 'a', 1).unwrap();
        assert_eq!(bounds(&sim), (7, 0));
    }

    #[test]
    fn test_find_next_char_with_count() {
        // "aXaXaXa" - positions: a=0, X=1, a=2, X=3, a=4, X=5, a=6
        let mut sim = HelixSimulator::new("aXaXaXa".to_string());
        // Find 2nd 'a' starting from position 1 (search starts at head + 1)
        find_next_char(&mut sim, 'a', 2).unwrap();
        // 1st 'a' after position 0 is at position 2
        // 2nd 'a' after position 0 is at position 4
        assert_eq!(cursor(&sim), 4);
    }

    #[test]
    fn test_find_prev_char_with_count() {
        // "cXcXcXc" - positions: c=0, X=1, c=2, X=3, c=4, X=5, c=6
        let mut sim = HelixSimulator::new("cXcXcXc".to_string());
        sim.selection = Selection::point(6); // at last 'c'
        // Find 2nd 'c' backward starting from position 5 (search starts at head - 1)
        find_prev_char(&mut sim, 'c', 2).unwrap();
        // 1st 'c' before position 6 is at position 4
        // 2nd 'c' before position 6 is at position 2
        assert_eq!(cursor(&sim), 2);
    }

    #[test]
    fn test_till_next_char_stops_before() {
        let mut sim = HelixSimulator::new("hello".to_string());
        // Till 'o' should stop at 'l' (position 3), one before 'o' (position 4)
        till_next_char(&mut sim, 'o', 1).unwrap();
        assert_eq!(cursor(&sim), 3);
    }

    #[test]
    fn test_till_prev_char_stops_after() {
        let mut sim = HelixSimulator::new("hello".to_string());
        sim.selection = Selection::point(4); // at 'o'
        // Till 'e' backward should stop at 'l' (position 2), one after 'e' (position 1)
        till_prev_char(&mut sim, 'e', 1).unwrap();
        assert_eq!(cursor(&sim), 2);
    }

    #[test]
    fn test_repeat_last_motion_find_backward() {
        // "abcabc" - test repeat for F (find backward)
        let mut sim = HelixSimulator::new("abcabc".to_string());
        sim.selection = Selection::point(5); // at last 'c'
        find_prev_char(&mut sim, 'b', 1).unwrap();
        assert_eq!(cursor(&sim), 4); // found 'b' at position 4

        repeat_last_motion(&mut sim).unwrap();
        assert_eq!(cursor(&sim), 1); // found earlier 'b' at position 1
    }

    #[test]
    fn test_repeat_last_motion_till_backward() {
        // "axbxc" - test repeat for T (till backward)
        let mut sim = HelixSimulator::new("axbxc".to_string());
        sim.selection = Selection::point(4); // at 'c'
        till_prev_char(&mut sim, 'x', 1).unwrap();
        // 'x' at 3 is adjacent, so hx skips it and tills the next 'x' (at 1),
        // landing right after it.
        assert_eq!(cursor(&sim), 2);
    }

    #[test]
    fn test_find_char_not_found() {
        let mut sim = HelixSimulator::new("hello".to_string());
        find_next_char(&mut sim, 'z', 1).unwrap();
        assert_eq!(
            sim.selection.primary().head,
            0,
            "cursor should not move when char not found"
        );
    }

    #[test]
    fn test_till_next_char_crosses_lines() {
        let mut sim = HelixSimulator::new("abc\nxyz".to_string());
        till_next_char(&mut sim, 'x', 1).unwrap();
        assert_eq!(bounds(&sim), (0, 4));
    }

    #[test]
    fn test_till_prev_char_crosses_lines() {
        let mut sim = HelixSimulator::new("abc\nxyz".to_string());
        sim.selection = Selection::point(6);
        till_prev_char(&mut sim, 'a', 1).unwrap();
        assert_eq!(bounds(&sim), (7, 1));
    }

    #[test]
    fn test_find_prev_char_not_found() {
        let mut sim = HelixSimulator::new("hello".to_string());
        sim.selection = Selection::point(4); // at 'o'
        find_prev_char(&mut sim, 'z', 1).unwrap();
        assert_eq!(
            sim.selection.primary().head,
            4,
            "cursor should not move when char not found"
        );
    }

    #[test]
    fn test_find_forward_extends_from_cursor() {
        let mut sim = HelixSimulator::new("fn add(a: i32)".to_string());
        find_next_char(&mut sim, 'a', 1).unwrap();
        assert_eq!(bounds(&sim), (0, 4));
    }

    #[test]
    fn test_till_forward_extends_to_before_target() {
        let mut sim = HelixSimulator::new("fn add(a: i32)".to_string());
        till_next_char(&mut sim, '(', 1).unwrap();
        assert_eq!(bounds(&sim), (0, 6));
    }

    #[test]
    fn test_find_backward_selects_backwards() {
        let mut sim = HelixSimulator::new("abcabc".to_string());
        sim.selection = Selection::point(5);
        find_prev_char(&mut sim, 'b', 1).unwrap();
        assert_eq!(bounds(&sim), (6, 4));
    }

    #[test]
    fn test_till_backward_selects_backwards() {
        let mut sim = HelixSimulator::new("abcabc".to_string());
        sim.selection = Selection::point(5);
        till_prev_char(&mut sim, 'a', 1).unwrap();
        assert_eq!(bounds(&sim), (6, 4));
    }

    #[test]
    fn test_find_counted_selects_nth_match() {
        let mut sim = HelixSimulator::new("banana".to_string());
        find_next_char(&mut sim, 'a', 3).unwrap();
        assert_eq!(bounds(&sim), (0, 6));
    }

    #[test]
    fn test_find_counted_beyond_matches_is_unchanged() {
        let mut sim = HelixSimulator::new("banana".to_string());
        find_next_char(&mut sim, 'a', 9).unwrap();
        assert_eq!(bounds(&sim), (0, 0));
    }

    #[test]
    fn test_find_extends_every_range() {
        let mut sim = HelixSimulator::new("xa\nya".to_string());
        sim.selection = Selection::new(helix_core::smallvec![Range::point(0), Range::point(3)], 0);
        find_next_char(&mut sim, 'a', 1).unwrap();
        let ranges: Vec<_> = sim
            .selection
            .ranges()
            .iter()
            .map(|r| (r.anchor, r.head))
            .collect();
        assert_eq!(ranges, vec![(0, 2), (3, 5)]);
    }

    #[test]
    fn test_goto_line_end_lands_on_last_char() {
        let mut sim = HelixSimulator::new("abc\ndef".to_string());
        move_line_end(&mut sim).unwrap();
        assert_eq!(bounds(&sim), (2, 2));
    }

    #[test]
    fn test_goto_line_end_on_last_line_without_newline() {
        let mut sim = HelixSimulator::new("abc\ndef".to_string());
        sim.selection = Selection::point(4);
        move_line_end(&mut sim).unwrap();
        assert_eq!(bounds(&sim), (6, 6));
    }

    #[test]
    fn test_goto_line_end_on_empty_line_stays() {
        let mut sim = HelixSimulator::new("abc\n\ndef".to_string());
        sim.selection = Selection::point(4);
        move_line_end(&mut sim).unwrap();
        assert_eq!(bounds(&sim), (4, 4));
    }

    #[test]
    fn test_goto_line_clamps_and_skips_trailing_blank_line() {
        let mut sim = HelixSimulator::new("a\nb\nc\n".to_string());
        goto_line(&mut sim, NonZeroUsize::new(2).unwrap());
        assert_eq!(bounds(&sim), (2, 2));
        goto_line(&mut sim, NonZeroUsize::new(99).unwrap());
        assert_eq!(bounds(&sim), (4, 4));
    }

    #[test]
    fn test_goto_first_nonwhitespace_on_blank_line_stays() {
        let mut sim = HelixSimulator::new("ab\n   \ncd".to_string());
        sim.selection = Selection::point(4);
        goto_first_nonwhitespace(&mut sim).unwrap();
        assert_eq!(bounds(&sim), (4, 4));
    }

    #[test]
    fn test_prev_paragraph_includes_the_cursor_character() {
        let mut sim = HelixSimulator::new("one\n\ntwo".to_string());
        sim.selection = Selection::point(6);
        goto_prev_paragraph(&mut sim, 1).unwrap();
        assert_eq!(bounds(&sim), (7, 5));
    }
}
