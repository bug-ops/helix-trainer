//! Macro recording (`Q`) for the Helix simulator
//!
//! A macro is the keys typed between two `Q` presses. Stopping writes them as
//! key text ([`macro_text`](super::keys::macro_text)) to a register (`@`, or
//! the one named by `"<reg>Q`), and `q` / `"<reg>q` type whatever text that
//! register holds, so a recording can be pasted and yanked text can be run.
//!
//! The simulator's public entry points feed the recorder: one player action is
//! recorded as the keys that type it, failed actions too, as in `hx`. A `.` is
//! recorded as `.`, and `q` is not recorded, nor run, while recording. Keys a
//! player abandons before they make a command are not recorded.
//!
//! # Replay budget
//!
//! `q` is refused before it types anything when its keys times the count are
//! over the limit. A `.` or a counted command makes one key run many steps, so
//! a running replay is also allowed that many steps and no more.
//!
//! # Relationship to `.`-repeat
//!
//! This is a second recorder alongside [`crate::helix::repeat`], and the two
//! stay separate because they keep different things for different lifetimes.
//! `.`-repeat keeps one Insert session (entry command, typed text, keys),
//! replaced by the next Insert session and running all along. A macro keeps
//! every key, only between the two `Q` presses.
//!
//! # Known limitation
//!
//! Macro state lives on the simulator, not the screen. Bare `q` is consumed
//! by the Task/MiniGame screens themselves in a few states (`MiniGame`
//! game-over -> `QuitApp`, `MiniGame` paused -> `MiniGameBackToMenu`; see
//! `ui/key_dispatch/handlers.rs`), so pausing or ending a session mid-recording
//! silently drops the in-progress recording along with the rest of the
//! simulator state. Not addressed here - out of scope for this change.

use std::num::NonZeroUsize;

use crossterm::event::KeyEvent;

use super::error::SimulatorError;
use super::register::WriteTarget;

/// Most keys one `q` key press may type, its count included, and most steps it
/// may run
///
/// Replay runs on the UI thread, so a counted replay of a long macro would
/// freeze it.
pub(crate) const MAX_REPLAY_OPERATIONS: usize = 10_000;

/// Refuse a replay of `count` repetitions of `keys` keys that is over
/// [`MAX_REPLAY_OPERATIONS`].
///
/// It is known before any key is typed. The work the keys do is bounded by
/// [`MacroRecorder::charge_step`].
///
/// # Errors
///
/// [`SimulatorError::ReplayBudgetExceeded`] when the replay is over the budget.
pub(crate) fn check_replay_budget(
    keys: usize,
    count: Option<NonZeroUsize>,
) -> Result<(), SimulatorError> {
    let repetitions = count.map_or(1, NonZeroUsize::get);
    if keys.saturating_mul(repetitions) > MAX_REPLAY_OPERATIONS {
        return Err(SimulatorError::ReplayBudgetExceeded {
            max: MAX_REPLAY_OPERATIONS,
        });
    }
    Ok(())
}

/// The recording in progress and the allowance of a running replay
#[derive(Clone, Debug, Default)]
pub(crate) struct MacroRecorder {
    /// `Some` while recording: the destination and the keys so far
    recording: Option<(WriteTarget, Vec<KeyEvent>)>,
    /// `Some` while `q` types a macro: the steps it may still run
    steps_left: Option<usize>,
}

impl MacroRecorder {
    /// Create an idle recorder
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Whether a macro is currently being recorded
    pub(crate) fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Start recording a macro destined for `target`
    pub(crate) fn start(&mut self, target: WriteTarget) {
        self.recording = Some((target, Vec::new()));
    }

    /// Stop recording: the register it was started for and what was recorded,
    /// or `None` when idle
    ///
    /// An empty recording is returned too, and overwrites the register, as in
    /// Helix: there is no gesture that cancels a recording.
    pub(crate) fn stop(&mut self) -> Option<(WriteTarget, Vec<KeyEvent>)> {
        self.recording.take()
    }

    /// Append the keys of one action, if currently recording.
    ///
    /// Recording is not length-capped: it is bounded by what the player types,
    /// and truncating would drop the closing Escape of an Insert excursion.
    pub(crate) fn record(&mut self, keys: Vec<KeyEvent>) {
        if let Some((_, recorded)) = self.recording.as_mut() {
            recorded.extend(keys);
        }
    }

    /// Start limiting the steps to [`MAX_REPLAY_OPERATIONS`], until
    /// [`Self::end_replay`].
    pub(crate) fn begin_replay(&mut self) {
        self.steps_left = Some(MAX_REPLAY_OPERATIONS);
    }

    /// Stop limiting the steps.
    pub(crate) fn end_replay(&mut self) {
        self.steps_left = None;
    }

    /// Count one step about to run; free outside a replay.
    ///
    /// # Errors
    ///
    /// [`SimulatorError::ReplayBudgetExceeded`] when the replay has none left.
    pub(crate) fn charge_step(&mut self) -> Result<(), SimulatorError> {
        if let Some(left) = self.steps_left.as_mut() {
            *left = left
                .checked_sub(1)
                .ok_or(SimulatorError::ReplayBudgetExceeded {
                    max: MAX_REPLAY_OPERATIONS,
                })?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};

    fn typed(ch: char) -> Vec<KeyEvent> {
        vec![KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE)]
    }

    fn recorded(recorder: &mut MacroRecorder) -> Vec<KeyEvent> {
        recorder.stop().expect("recording").1
    }

    #[test]
    fn new_recorder_is_idle() {
        let mut recorder = MacroRecorder::new();
        assert!(!recorder.is_recording());
        assert_eq!(recorder.stop(), None);
    }

    #[test]
    fn stopping_returns_the_destination_and_the_keys() {
        let mut recorder = MacroRecorder::new();
        recorder.start(WriteTarget::Unnamed);
        assert!(recorder.is_recording());

        recorder.record(typed('h'));
        recorder.record(typed('d'));

        assert_eq!(
            recorder.stop(),
            Some((WriteTarget::Unnamed, [typed('h'), typed('d')].concat()))
        );
        assert!(!recorder.is_recording());
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn record_is_noop_when_not_recording() {
        let mut recorder = MacroRecorder::new();
        recorder.record(typed('h'));
        recorder.start(WriteTarget::Unnamed);
        assert!(recorded(&mut recorder).is_empty());
    }

    #[test]
    fn the_replay_budget_counts_every_repetition() {
        assert_eq!(check_replay_budget(100, NonZeroUsize::new(100)), Ok(()));
        assert_eq!(
            check_replay_budget(100, NonZeroUsize::new(101)),
            Err(SimulatorError::ReplayBudgetExceeded {
                max: MAX_REPLAY_OPERATIONS
            })
        );
        assert!(check_replay_budget(2, Some(NonZeroUsize::MAX)).is_err());
    }

    #[test]
    fn steps_are_limited_only_during_a_replay() {
        let mut recorder = MacroRecorder::new();
        recorder.begin_replay();
        for _ in 0..MAX_REPLAY_OPERATIONS {
            assert_eq!(recorder.charge_step(), Ok(()));
        }
        assert!(recorder.charge_step().is_err());

        recorder.end_replay();
        assert_eq!(recorder.charge_step(), Ok(()));
    }
}
