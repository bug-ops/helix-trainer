//! What a player did, and when
//!
//! A session records every executed action as a [`UserAction`] around a
//! [`RecordedAction`]. The review-card id of a command is derived once, when
//! the action is recorded, so completion checks, FSRS and quests never
//! re-parse a string.

use std::time::Duration;

use crate::helix::RecordedAction;
use crate::ids::CommandId;

/// An action taken during gameplay with its timestamp.
///
/// Stores the typed action and the time it happened, for action-sequence and
/// timing analytics.
///
/// # Examples
///
/// ```
/// use helix_trainer::game::{RecordedAction, UserAction};
/// use helix_trainer::helix::normal_command::NormalCommand;
/// use std::time::Duration;
///
/// let delete = RecordedAction::Command(NormalCommand::parse("d")?);
/// let action = UserAction::new(delete, Duration::from_secs(1));
/// assert_eq!(action.command_id().map(|id| id.as_str()), Some("d"));
/// assert_eq!(action.timestamp, Duration::from_secs(1));
/// # Ok::<(), helix_trainer::helix::error::SimulatorError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserAction {
    action: RecordedAction,
    command_id: Option<CommandId>,
    /// Elapsed time when action was performed
    pub timestamp: Duration,
}

impl UserAction {
    /// Record `action` as taken at `timestamp`.
    #[must_use]
    pub fn new(action: RecordedAction, timestamp: Duration) -> Self {
        let command_id = action.command_id();
        Self {
            action,
            command_id,
            timestamp,
        }
    }

    /// What was done.
    #[must_use]
    pub fn action(&self) -> &RecordedAction {
        &self.action
    }

    /// The review-card id of the action, `None` for Insert-mode input and `Escape`.
    #[must_use]
    pub fn command_id(&self) -> Option<&CommandId> {
        self.command_id.as_ref()
    }
}
