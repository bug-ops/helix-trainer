//! Macro recording and replay (`Q`/`q`) for the Helix simulator
//!
//! `Q` toggles recording of successfully-executed actions into an unnamed
//! macro register; `q` runs them again through the dispatch path of live
//! input, so replay never duplicates dispatch logic.
//!
//! # Relationship to `.`-repeat
//!
//! This is a second recorder alongside [`crate::helix::repeat`], and the two
//! stay separate because they keep different things for different lifetimes.
//! `.`-repeat keeps one Insert session (entry command, typed text, keys),
//! replaced by the next Insert session and running all along. A macro keeps
//! every [`RecordedAction`], Normal-mode commands included, only between the
//! two `Q` presses. One recorder would have to track both boundaries and
//! filter one view out of the other.
//!
//! `.` pressed while recording is captured, but not as the literal `.`
//! character - `execute_repeat_impl` replays the last action by dispatching
//! once per expanded command, and each of those
//! calls hits the recording tap independently (with `is_replaying == false`,
//! since macro-replay state and repeat-replay state are separate flags).
//! Recording therefore captures the *expansion* of `.`, not `.` itself. This
//! is deterministic (it doesn't depend on repeat-buffer state at replay
//! time), which is arguably better than literal-`.` capture would be.
//!
//! `q` pressed while recording is, by contrast, a deliberate no-op rather
//! than a nested replay: replayed commands run with `is_replaying == true`,
//! which is exactly what makes `MacroRecorder::record` skip them, so a
//! `q`-triggered replay's effects would apply to the document while not
//! being captured into the macro currently being recorded - the resulting
//! macro would silently not match what the user watched happen on screen.
//! The dispatcher checks `is_recording_macro()` before calling
//! `execute_macro_replay()` and skips the call entirely when recording is
//! active.
//!
//! # Known limitation
//!
//! Macro state lives on the simulator, not the screen. Bare `q` is consumed
//! by the Task/MiniGame screens themselves in a few states (`MiniGame`
//! game-over -> `QuitApp`, `MiniGame` paused -> `MiniGameBackToMenu`; see
//! `ui/key_dispatch/handlers.rs`), so pausing or ending a session mid-recording
//! silently drops the in-progress recording along with the rest of the
//! simulator state. Not addressed here - out of scope for this change.
//!
//! # Deferred
//!
//! - TODO(#619): named macro registers (`"<reg>q`) - `RegisterFile` stores a
//!   single `String` per register, not a `Vec<String>`, so this needs a
//!   register-file change beyond this MVP's single unnamed register.

use std::num::NonZeroUsize;

use super::RecordedAction;
use super::error::SimulatorError;

/// Most recorded actions one `q` key press may run, its count included
///
/// Replay runs on the UI thread, so a counted replay of a long macro would
/// freeze it.
pub(crate) const MAX_REPLAY_OPERATIONS: usize = 10_000;

/// Maximum macro-replay recursion depth
///
/// Kept as a counter separate from `.`-repeat's `MAX_REPEAT_DEPTH`
/// (`simulator/mod.rs`) rather than sharing it: the two budgets bound
/// different recursion, and conflating them would let a macro replay
/// borrow the repeat budget or vice versa. In practice `q` is skipped
/// outright while already replaying (see [`MacroRecorder::begin_replay`]),
/// so depth cannot exceed 1 through that path today; this cap is defense in
/// depth against future changes to that invariant.
const MAX_MACRO_DEPTH: usize = 10;

/// Records and replays a single unnamed `Q`/`q` macro
#[derive(Clone, Debug, Default)]
pub(crate) struct MacroRecorder {
    /// `Some` while recording; accumulates actions as they execute
    recording: Option<Vec<RecordedAction>>,
    /// The last macro stopped-and-stored by `Q`, ready for `q` to replay
    stored: Vec<RecordedAction>,
    /// Set for the duration of a `q` replay, so the recording tap in
    /// the dispatcher does not capture replayed actions
    is_replaying: bool,
    /// Current macro-replay recursion depth
    replay_depth: usize,
}

impl MacroRecorder {
    /// Create a new, empty recorder (nothing recorded, nothing stored)
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Whether a macro is currently being recorded
    pub(crate) fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Whether a macro replay (`q`) is currently in progress
    #[cfg(test)]
    pub(crate) fn is_replaying(&self) -> bool {
        self.is_replaying
    }

    /// Toggle recording (`Q`): start if idle, stop-and-store if active
    ///
    /// Deliberately unconditional: stopping a recording that captured
    /// nothing (e.g. `Q` immediately followed by `Q`) overwrites `stored`
    /// with the empty recording, discarding any previously-stored macro.
    /// This matches real Helix's `Q`/`q` parity - there is no separate
    /// "cancel recording without saving" gesture.
    pub(crate) fn toggle(&mut self) {
        match self.recording.take() {
            Some(commands) => self.stored = commands,
            None => self.recording = Some(Vec::new()),
        }
    }

    /// Record a successfully-executed action, if currently recording and
    /// not itself part of a replay.
    ///
    /// Recording is not length-capped: it is bounded by the session action
    /// limit, and truncating would drop the closing Escape of an Insert
    /// excursion.
    pub(crate) fn record(&mut self, action: impl FnOnce() -> RecordedAction) {
        if self.is_replaying {
            return;
        }
        if let Some(commands) = self.recording.as_mut() {
            commands.push(action());
        }
    }

    /// The actions stored by the last completed recording
    pub(crate) fn stored(&self) -> &[RecordedAction] {
        &self.stored
    }

    /// Refuse a replay of `count` repetitions that is over [`MAX_REPLAY_OPERATIONS`].
    ///
    /// The stored actions are already expanded (a `.` or a counted command is
    /// recorded as what it ran), so the whole cost is known before any runs.
    pub(crate) fn check_replay_budget(
        &self,
        count: Option<NonZeroUsize>,
    ) -> Result<(), SimulatorError> {
        let repetitions = count.map_or(1, NonZeroUsize::get);
        if self.stored.len().saturating_mul(repetitions) > MAX_REPLAY_OPERATIONS {
            return Err(SimulatorError::ReplayBudgetExceeded {
                max: MAX_REPLAY_OPERATIONS,
            });
        }
        Ok(())
    }

    /// Attempt to begin a replay.
    ///
    /// Returns `false` (and changes nothing) if there is nothing stored, a
    /// replay is already in progress, or the depth budget is exhausted.
    /// Callers must pair a successful `begin_replay` with [`Self::end_replay`].
    pub(crate) fn begin_replay(&mut self) -> bool {
        if self.is_replaying || self.stored.is_empty() || self.replay_depth >= MAX_MACRO_DEPTH {
            return false;
        }
        self.is_replaying = true;
        self.replay_depth += 1;
        true
    }

    /// End a replay started by a successful [`Self::begin_replay`]
    pub(crate) fn end_replay(&mut self) {
        self.is_replaying = false;
        self.replay_depth = self.replay_depth.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::InsertInput;

    fn typed(text: &str) -> RecordedAction {
        RecordedAction::Insert(InsertInput::parse(text))
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn new_recorder_is_idle() {
        let recorder = MacroRecorder::new();
        assert!(!recorder.is_recording());
        assert!(!recorder.is_replaying());
        assert!(recorder.stored().is_empty());
    }

    #[test]
    fn toggle_starts_and_stops_recording() {
        let mut recorder = MacroRecorder::new();
        recorder.toggle();
        assert!(recorder.is_recording());

        recorder.record(|| typed("h"));
        recorder.record(|| typed("d"));
        recorder.toggle();

        assert!(!recorder.is_recording());
        assert_eq!(recorder.stored(), [typed("h"), typed("d")]);
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn record_is_noop_when_not_recording() {
        let mut recorder = MacroRecorder::new();
        recorder.record(|| typed("h"));
        recorder.toggle(); // start
        recorder.toggle(); // stop, nothing was recorded before start
        assert!(recorder.stored().is_empty());
    }

    #[test]
    fn the_replay_budget_counts_every_repetition() {
        let mut recorder = MacroRecorder::new();
        recorder.toggle();
        for _ in 0..100 {
            recorder.record(|| typed("h"));
        }
        recorder.toggle();

        assert_eq!(recorder.check_replay_budget(NonZeroUsize::new(100)), Ok(()));
        assert_eq!(
            recorder.check_replay_budget(NonZeroUsize::new(101)),
            Err(SimulatorError::ReplayBudgetExceeded {
                max: MAX_REPLAY_OPERATIONS
            })
        );
        assert!(
            recorder
                .check_replay_budget(Some(NonZeroUsize::MAX))
                .is_err()
        );
    }

    #[test]
    fn record_keeps_every_command() {
        const COMMANDS: usize = 250;
        let mut recorder = MacroRecorder::new();
        recorder.toggle();
        for _ in 0..COMMANDS {
            recorder.record(|| typed("h"));
        }
        recorder.toggle();
        assert_eq!(recorder.stored().len(), COMMANDS);
    }

    #[test]
    fn begin_replay_fails_when_nothing_stored() {
        let mut recorder = MacroRecorder::new();
        assert!(!recorder.begin_replay());
    }

    #[test]
    fn begin_replay_fails_while_already_replaying() {
        let mut recorder = MacroRecorder::new();
        recorder.toggle();
        recorder.record(|| typed("h"));
        recorder.toggle();

        assert!(recorder.begin_replay());
        assert!(!recorder.begin_replay());

        recorder.end_replay();
        assert!(recorder.begin_replay());
    }

    #[test]
    fn record_is_noop_during_replay() {
        let mut recorder = MacroRecorder::new();
        recorder.toggle();
        recorder.record(|| typed("h"));
        recorder.toggle();

        recorder.begin_replay();
        recorder.record(|| typed("j")); // must not be captured
        recorder.end_replay();

        assert_eq!(recorder.stored(), [typed("h")]);
    }

    #[test]
    fn end_replay_depth_never_underflows() {
        let mut recorder = MacroRecorder::new();
        // end_replay without a matching begin_replay must not panic.
        recorder.end_replay();
        recorder.end_replay();
        assert!(!recorder.is_replaying());
    }
}
