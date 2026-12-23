//! Macro replay (`q`): the keys of a register, typed into the simulator

use std::num::NonZeroUsize;

use crossterm::event::KeyEvent;

use super::{AnyModeSimulator, commands};
use crate::helix::InsertInput;
use crate::helix::error::SimulatorError;
use crate::helix::keys::key_mapping::arrow_movement;
use crate::helix::keys::{HandlerResult, InputStateMachine, KeyRule, handle_insert_mode_input};
use crate::helix::normal_command::NormalCommand;

impl AnyModeSimulator {
    /// Type `keys` `count` times over, through one input state machine.
    ///
    /// As in `hx`, a step that fails does not stop the replay, and a sequence
    /// left open at the end is dropped. The replay may run as many steps as the
    /// budget allows keys.
    ///
    /// # Errors
    ///
    /// [`SimulatorError::DocumentTooLarge`] and
    /// [`SimulatorError::ReplayBudgetExceeded`], which stop the replay; the
    /// caller rolls the whole key press back.
    pub(super) fn type_macro(
        &mut self,
        keys: &[KeyEvent],
        count: Option<NonZeroUsize>,
    ) -> Result<(), SimulatorError> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut machine = InputStateMachine::new();
        self.macro_recorder_mut().begin_replay();
        let result = std::iter::repeat_n(keys, count.map_or(1, NonZeroUsize::get))
            .flatten()
            .try_for_each(|&key| match self.type_macro_key(&mut machine, key) {
                Err(
                    error @ (SimulatorError::DocumentTooLarge { .. }
                    | SimulatorError::ReplayBudgetExceeded { .. }),
                ) => Err(error),
                Err(error) => {
                    tracing::debug!(%error, "macro step failed; the replay goes on");
                    Ok(())
                }
                Ok(()) => Ok(()),
            });
        self.macro_recorder_mut().end_replay();
        result
    }

    /// One replayed key, resolved as a live key press is. `Q` and `q` do nothing here.
    fn type_macro_key(
        &mut self,
        machine: &mut InputStateMachine,
        key: KeyEvent,
    ) -> Result<(), SimulatorError> {
        if self.is_insert_mode() {
            return handle_insert_mode_input(key).map_or(Ok(()), |text| {
                commands::execute_insert_any_mode(self, &InsertInput::parse(&text))
            });
        }
        let key = match machine.state().key_rule(key) {
            KeyRule::Take(taken) => taken,
            KeyRule::Ignore => return Ok(()),
            KeyRule::Command => arrow_movement(key.code)
                .filter(|_| key.modifiers.is_empty())
                .unwrap_or(key),
        };
        match machine.process_key(key) {
            HandlerResult::Execute(NormalCommand::Macro(_))
            | HandlerResult::Stay
            | HandlerResult::Cancel => Ok(()),
            HandlerResult::Execute(command) => commands::execute_normal_any_mode(self, &command),
            HandlerResult::Transition(_) => {
                machine.end_unmatched_replace(|from, count| self.check_surround_pairs(from, count))
            }
        }
    }
}
