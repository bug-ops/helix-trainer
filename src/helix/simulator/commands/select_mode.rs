//! Select (extend) mode: `v` toggles it, motions extend the selection and
//! the editing commands of Helix leave it.

use super::execute_normal_mode_command;
use super::movement;
use crate::grammar::commands::{
    CMD_ALIGN_SELECTIONS, CMD_DEDENT, CMD_DELETE_SELECTION, CMD_DELETE_SELECTION_NOYANK,
    CMD_ESCAPE, CMD_INDENT, CMD_MOVE_DOWN, CMD_MOVE_UP, CMD_PASTE_AFTER, CMD_PASTE_BEFORE,
    CMD_REPLACE_WITH_YANKED, CMD_SWITCH_CASE, CMD_SWITCH_CASE_ALT, CMD_SWITCH_TO_UPPERCASE,
    CMD_TOGGLE_COMMENTS, CMD_YANK, argument_command,
};
use crate::helix::error::SimulatorError;
use crate::helix::normal_command::NormalCommand;
use crate::helix::simulator::{EditorMode, HelixSimulator, NormalMode};
use helix_core::Range;
use helix_core::graphemes::prev_grapheme_boundary;
use std::num::NonZeroUsize;

/// Toggle Select mode (`v` command)
///
/// Entering widens a cursor past the final line break onto the last grapheme,
/// so the selection always covers a character, as in `hx`.
///
/// # Errors
///
/// Never fails: always returns `Ok(())`. The `Result` keeps the signature uniform
/// with the fallible commands that share the registry's function type.
pub fn toggle<M: EditorMode>(sim: &mut HelixSimulator<M>) -> Result<(), SimulatorError> {
    sim.select_mode = !sim.select_mode;
    if sim.select_mode {
        let slice = sim.doc.slice(..);
        sim.selection = sim.selection.clone().transform(|range| {
            if range.is_empty() && range.head == slice.len_chars() {
                Range::new(prev_grapheme_boundary(slice, range.anchor), range.head)
            } else {
                range
            }
        });
    }
    Ok(())
}

/// Run a Normal-mode command, applying the Select-mode rules around it
///
/// Motions read `select_mode` themselves and extend instead of moving, as the
/// `extend_*` commands of `hx` do (`v l l` covers the characters moved over).
/// Commands that call `exit_select_mode` in `hx` return to Normal mode.
pub(super) fn execute(
    sim: &mut HelixSimulator<NormalMode>,
    command: &NormalCommand,
) -> Result<(), SimulatorError> {
    if !sim.select_mode {
        return execute_normal_mode_command(sim, command);
    }

    if let Some((motion, count)) = counted_vertical_motion(command) {
        return motion(sim, count.get());
    }

    let result = execute_normal_mode_command(sim, command);
    if result.is_ok() && leaves_select_mode(&command.uncounted().to_string()) {
        sim.select_mode = false;
    }
    result
}

type VerticalMotion = fn(&mut HelixSimulator<NormalMode>, usize) -> Result<(), SimulatorError>;

/// `j` or `k` with a count. In Select mode `hx` moves that many lines at once
/// and refuses the empty line past the final break; single steps would stop on
/// the last text line instead.
pub(super) fn counted_vertical_motion(
    command: &NormalCommand,
) -> Option<(VerticalMotion, NonZeroUsize)> {
    let NormalCommand::Registered {
        command,
        count: Some(count),
    } = command
    else {
        return None;
    };
    let motion: VerticalMotion = match command.key() {
        CMD_MOVE_DOWN => movement::move_down,
        CMD_MOVE_UP => movement::move_up,
        _ => return None,
    };
    Some((motion, *count))
}

fn leaves_select_mode(base: &str) -> bool {
    let command = crate::grammar::commands::normalize_command_id(base);
    matches!(
        command.as_ref(),
        CMD_ESCAPE
            | CMD_DELETE_SELECTION
            | CMD_DELETE_SELECTION_NOYANK
            | CMD_YANK
            | CMD_PASTE_AFTER
            | CMD_PASTE_BEFORE
            | CMD_REPLACE_WITH_YANKED
            | CMD_INDENT
            | CMD_DEDENT
            | CMD_TOGGLE_COMMENTS
            | CMD_ALIGN_SELECTIONS
            | CMD_SWITCH_CASE
            | CMD_SWITCH_CASE_ALT
            | CMD_SWITCH_TO_UPPERCASE
            | "\"d"
            | "\"y"
            | "\"p"
            | "\"P"
            | "\"R"
    ) || argument_command(base).is_some()
}
