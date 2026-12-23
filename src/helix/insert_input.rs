//! Typed input of an Insert-mode simulator
//!
//! In Insert mode a command string is either typed text, `Escape`, or one of
//! the non-text keys ([`InsertAction`]). [`InsertInput`] names that split once,
//! so callers that already know which they have need not re-parse a string.

use super::normal_command::NormalCommand;
use super::repeat::InsertAction;
use super::typed_keys::{char_key, command_keys};
use crate::grammar::commands::CMD_ESCAPE;
use crossterm::event::KeyEvent;

/// One unit of input to an Insert-mode simulator.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::InsertInput;
///
/// assert_eq!(InsertInput::parse("Escape"), InsertInput::Escape);
/// assert_eq!(InsertInput::parse("x"), InsertInput::Text("x".to_string()));
/// assert_eq!(InsertInput::parse("Ctrl-w").command(), "Ctrl-w");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertInput {
    /// Typed text, inserted as is.
    Text(String),
    /// A non-text key: an arrow or an editing key such as `Ctrl-w` or `Tab`.
    Key(InsertAction),
    /// `Escape`: leave Insert mode.
    Escape,
}

impl InsertInput {
    /// Classify a command string the way the Insert-mode dispatcher always has.
    #[must_use]
    pub fn parse(cmd: &str) -> Self {
        if cmd == CMD_ESCAPE {
            Self::Escape
        } else if let Some(action) = InsertAction::parse(cmd) {
            Self::Key(action)
        } else {
            Self::Text(cmd.to_string())
        }
    }

    /// What a Normal-mode command types when it reaches Insert mode.
    ///
    /// `Escape` leaves the mode, a command named like an Insert-mode key is
    /// that key, and anything else is typed as it reads.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::helix::InsertInput;
    /// use helix_trainer::helix::normal_command::NormalCommand;
    ///
    /// let delete = NormalCommand::parse("3d")?;
    /// assert_eq!(InsertInput::from_command(&delete), InsertInput::Text("3d".to_string()));
    /// # Ok::<(), helix_trainer::helix::error::SimulatorError>(())
    /// ```
    #[must_use]
    pub fn from_command(command: &NormalCommand) -> Self {
        match command {
            NormalCommand::Escape => Self::Escape,
            NormalCommand::Registered {
                command,
                count: None,
            } => Self::parse(command.key()),
            other => Self::Text(other.to_string()),
        }
    }

    /// The key events that type this input: what a macro records for it.
    ///
    /// Empty only for empty text.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::helix::InsertInput;
    /// use helix_trainer::helix::keys::macro_text;
    ///
    /// let typed = InsertInput::parse("a b").keys();
    /// assert_eq!(macro_text::encode(&typed), "a<space>b");
    /// let delete_word = InsertInput::parse("Ctrl-w").keys();
    /// assert_eq!(macro_text::encode(&delete_word), "<C-w>");
    /// ```
    #[must_use]
    pub fn keys(&self) -> Vec<KeyEvent> {
        match self {
            Self::Text(text) => text.chars().map(char_key).collect(),
            Self::Key(action) => command_keys(action.command()).collect(),
            Self::Escape => command_keys(CMD_ESCAPE).collect(),
        }
    }

    /// The canonical command string that replays this input.
    #[must_use]
    pub fn command(&self) -> &str {
        match self {
            Self::Text(text) => text,
            Self::Key(action) => action.command(),
            Self::Escape => CMD_ESCAPE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::repeat::Movement;
    use crate::helix::simulator::InsertCommand;

    #[test]
    fn parse_matches_the_dispatcher_branches() {
        assert_eq!(InsertInput::parse("Escape"), InsertInput::Escape);
        assert_eq!(
            InsertInput::parse("Left"),
            InsertInput::Key(InsertAction::Move(Movement::Left))
        );
        assert_eq!(
            InsertInput::parse("Alt-Backspace"),
            InsertInput::Key(InsertAction::Edit(InsertCommand::DeleteWordBackward))
        );
        assert_eq!(InsertInput::parse("a"), InsertInput::Text("a".to_string()));
        assert_eq!(InsertInput::parse(""), InsertInput::Text(String::new()));
    }

    #[test]
    fn command_round_trips_through_parse() {
        for cmd in ["Escape", "Up", "Ctrl-u", "Tab", "x", "hello", " "] {
            let input = InsertInput::parse(cmd);
            assert_eq!(InsertInput::parse(input.command()), input, "{cmd}");
        }
    }

    #[test]
    fn a_command_types_what_its_string_would() {
        for cmd in [
            "Escape", "h", "3h", "d", "gg", "Alt-;", "Tab", "fa", "\"ay", ":goto 3", "2o",
        ] {
            if let Ok(command) = NormalCommand::parse(cmd) {
                assert_eq!(
                    InsertInput::from_command(&command),
                    InsertInput::parse(&command.to_string()),
                    "{cmd}"
                );
            }
        }
    }
}
