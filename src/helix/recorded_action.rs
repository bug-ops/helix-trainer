//! A simulator action kept typed
//!
//! The macro recorder stores these and a session records them, so nothing that
//! was parsed once is rendered and parsed again.

use std::borrow::Cow;

use super::InsertInput;
use super::normal_command::NormalCommand;
use crate::ids::CommandId;

/// One executed action: a Normal-mode command or Insert-mode input.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::{InsertInput, RecordedAction};
/// use helix_trainer::helix::normal_command::NormalCommand;
///
/// let delete = RecordedAction::Command(NormalCommand::parse("3d")?);
/// assert_eq!(delete.text(), "3d");
/// let typed = RecordedAction::Insert(InsertInput::parse("x"));
/// assert_eq!(typed.text(), "x");
/// # Ok::<(), helix_trainer::helix::error::SimulatorError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordedAction {
    /// A parsed Normal-mode command, count included.
    Command(NormalCommand),
    /// Typed text, `Escape` or an Insert-mode key.
    Insert(InsertInput),
}

impl RecordedAction {
    /// The canonical command string of the action.
    #[must_use]
    pub fn text(&self) -> Cow<'_, str> {
        match self {
            Self::Command(command) => Cow::Owned(command.to_string()),
            Self::Insert(input) => Cow::Borrowed(input.command()),
        }
    }

    /// The review-card id: Insert-mode input never makes a card.
    pub(crate) fn command_id(&self) -> Option<CommandId> {
        match self {
            Self::Command(command) => command.command_id(),
            Self::Insert(_) => None,
        }
    }
}
