//! The typed Normal-mode command
//!
//! Every Normal-mode command the input layer can produce is one value of the
//! closed enum [`NormalCommand`]. A command string (`3fa`, `"ay`, `:goto 3`)
//! is parsed into it exactly once, by [`NormalCommand::parse`]; its
//! [`Display`](fmt::Display) is the canonical string used for review-card
//! ids, key history and macros, so the string form is a rendering of the
//! value and never a second grammar. The simulator dispatches over the enum
//! exhaustively.

use std::fmt;
use std::num::NonZeroUsize;

use crossterm::event::KeyEvent;

use super::error::{SimulatorError, bound};
use super::register::Register;
use super::registry::{normal_registry, parse_counted_command, parse_register_command};
use super::simulator::InsertEntryCommand;
use super::simulator::command_line::CommandLine;
use super::typed_keys::{char_key, command_keys};
use crate::grammar::commands::{
    CMD_CHANGE, CMD_ESCAPE, CMD_GOTO_FIRST_NONBLANK, CMD_GOTO_FIRST_NONWHITESPACE, CMD_GOTO_LINE,
    CMD_KEEP_MATCHING, CMD_REMOVE_MATCHING, CMD_REPEAT, CMD_REPLACE, CMD_REPLAY_MACRO,
    CMD_SEARCH_BACKWARD, CMD_SEARCH_FORWARD, CMD_SELECT_REGEX, CMD_SELECT_REGISTER,
    CMD_SPLIT_SELECTION, CMD_TOGGLE_MACRO_RECORDING,
};
use crate::grammar::find::FindMotion;
use crate::ids::{CommandId, IdError, NormalizedCommand};

/// A command of the Normal-mode registry, by its canonical key.
///
/// Only the registry mints one ([`RegisteredCommand::lookup`]), so a value
/// always names a command that exists.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::normal_command::RegisteredCommand;
///
/// assert_eq!(RegisteredCommand::lookup("w").map(RegisteredCommand::key), Some("w"));
/// assert!(RegisteredCommand::lookup("no-such-command").is_none());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegisteredCommand(&'static str);

impl RegisteredCommand {
    /// The registered command with this key, if there is one.
    #[must_use]
    pub fn lookup(key: &str) -> Option<Self> {
        normal_registry().canonical_key(key).map(Self)
    }

    /// The command's key in the registry.
    #[must_use]
    pub fn key(self) -> &'static str {
        self.0
    }
}

/// The `Q` / `q` macro commands, on the register named by a `"<reg>` prefix or
/// [`Register::MACRO`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroOp {
    /// `Q`: start or stop recording.
    ToggleRecording {
        /// Where a recording started here is stored.
        register: Register,
    },
    /// `q`: replay a recorded macro.
    Replay {
        /// The register holding the macro.
        register: Register,
        /// How many times to replay it.
        count: Option<NonZeroUsize>,
    },
}

impl MacroOp {
    /// The key that runs the macro command.
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::ToggleRecording { .. } => CMD_TOGGLE_MACRO_RECORDING,
            Self::Replay { .. } => CMD_REPLAY_MACRO,
        }
    }

    /// The register the command records into or replays.
    #[must_use]
    pub fn register(self) -> Register {
        match self {
            Self::ToggleRecording { register } | Self::Replay { register, .. } => register,
        }
    }

    /// The macro command the operation key after `"<reg>` names, if it is one.
    fn on_register(key: char, register: Register, count: Option<NonZeroUsize>) -> Option<Self> {
        match key.to_string().as_str() {
            CMD_TOGGLE_MACRO_RECORDING => Some(Self::ToggleRecording { register }),
            CMD_REPLAY_MACRO => Some(Self::Replay { register, count }),
            _ => None,
        }
    }
}

/// A surround command (`ms`, `md`, `mr`) with its arguments.
///
/// `ms` has no count: Helix ignores it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurroundOp {
    /// `ms<c>`: surround the selection with `c`.
    Add(char),
    /// `md<c>`: delete the surrounding `c` pair.
    Delete {
        /// The pair to delete.
        pair: char,
        /// Which enclosing pair, counting from the innermost.
        count: Option<NonZeroUsize>,
    },
    /// `mr<from><to>`: replace the `from` pair with `to`.
    Replace {
        /// The pair to replace.
        from: char,
        /// The pair that takes its place.
        to: char,
        /// Which enclosing pair, counting from the innermost.
        count: Option<NonZeroUsize>,
    },
}

/// Whether a text object includes its delimiters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextObjectScope {
    /// `ma`: around, delimiters included.
    Around,
    /// `mi`: inside, delimiters excluded.
    Inside,
}

impl TextObjectScope {
    fn key(self) -> char {
        match self {
            Self::Around => 'a',
            Self::Inside => 'i',
        }
    }
}

/// What a register prefix (`"<reg>`) applies to. `c` is an Insert entry
/// ([`InsertEntryCommand::Change`]), not listed here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterOp {
    /// `y`: yank into the register.
    Yank,
    /// `p`: paste after from the register.
    PasteAfter {
        /// How many copies to insert.
        count: Option<NonZeroUsize>,
    },
    /// `P`: paste before from the register.
    PasteBefore {
        /// How many copies to insert.
        count: Option<NonZeroUsize>,
    },
    /// `R`: replace the selection with the register.
    ReplaceWithYanked {
        /// How many copies to insert.
        count: Option<NonZeroUsize>,
    },
    /// `d`: delete into the register.
    Delete,
}

impl RegisterOp {
    /// The operation bound to `key` after a register prefix, without a count.
    #[must_use]
    pub fn from_key(key: char) -> Option<Self> {
        match key {
            'y' => Some(Self::Yank),
            'p' => Some(Self::PasteAfter { count: None }),
            'P' => Some(Self::PasteBefore { count: None }),
            'R' => Some(Self::ReplaceWithYanked { count: None }),
            'd' => Some(Self::Delete),
            _ => None,
        }
    }

    /// The same operation with `count`; `y` and `d` have none.
    fn with_count(self, count: Option<NonZeroUsize>) -> Self {
        match self {
            Self::PasteAfter { .. } => Self::PasteAfter { count },
            Self::PasteBefore { .. } => Self::PasteBefore { count },
            Self::ReplaceWithYanked { .. } => Self::ReplaceWithYanked { count },
            Self::Yank | Self::Delete => self,
        }
    }

    fn count(self) -> Option<NonZeroUsize> {
        match self {
            Self::PasteAfter { count }
            | Self::PasteBefore { count }
            | Self::ReplaceWithYanked { count } => count,
            Self::Yank | Self::Delete => None,
        }
    }

    fn key(self) -> char {
        match self {
            Self::Yank => 'y',
            Self::PasteAfter { .. } => 'p',
            Self::PasteBefore { .. } => 'P',
            Self::ReplaceWithYanked { .. } => 'R',
            Self::Delete => 'd',
        }
    }
}

/// Which prompt command a pattern was typed for.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::normal_command::PromptKind;
///
/// assert_eq!(PromptKind::SearchBackward.command_id(), "?");
/// assert_eq!(PromptKind::RemoveSelections.command_id(), "Alt-K");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    /// `s` - select all regex matches within the current selection
    SelectRegex,
    /// `S` - split the current selection on a regex delimiter
    SplitSelection,
    /// `/` - select the next regex match after the cursor
    Search,
    /// `?` - select the previous regex match before the cursor
    SearchBackward,
    /// `K` - keep the selections whose text matches a regex
    KeepSelections,
    /// `Alt-K` - remove the selections whose text matches a regex
    RemoveSelections,
}

impl PromptKind {
    const ALL: [Self; 6] = [
        Self::SelectRegex,
        Self::SplitSelection,
        Self::Search,
        Self::SearchBackward,
        Self::KeepSelections,
        Self::RemoveSelections,
    ];

    /// The command id the prompt assembles its `"<id> <pattern>"` command from.
    #[must_use]
    pub fn command_id(self) -> &'static str {
        match self {
            Self::SelectRegex => CMD_SELECT_REGEX,
            Self::SplitSelection => CMD_SPLIT_SELECTION,
            Self::Search => CMD_SEARCH_FORWARD,
            Self::SearchBackward => CMD_SEARCH_BACKWARD,
            Self::KeepSelections => CMD_KEEP_MATCHING,
            Self::RemoveSelections => CMD_REMOVE_MATCHING,
        }
    }

    /// The single prompt character shown in the footer; `Alt-K` shows `!`
    /// (negated keep) to stay distinguishable from `K`.
    #[must_use]
    pub fn prefix(self) -> char {
        match self {
            Self::SelectRegex => 's',
            Self::SplitSelection => 'S',
            Self::Search => '/',
            Self::SearchBackward => '?',
            Self::KeepSelections => 'K',
            Self::RemoveSelections => '!',
        }
    }

    fn strip_from(cmd: &str) -> Option<(Self, &str)> {
        Self::ALL.into_iter().find_map(|kind| {
            cmd.strip_prefix(kind.command_id())
                .and_then(|rest| rest.strip_prefix(' '))
                .map(|pattern| (kind, pattern))
        })
    }
}

/// A Normal-mode command, closed over everything the input layer can produce.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::normal_command::NormalCommand;
///
/// let command = NormalCommand::parse("3fa")?;
/// assert_eq!(command.to_string(), "3fa");
/// assert_eq!(command.count().map(|c| c.get()), Some(3));
/// assert!(NormalCommand::parse("no-such-command").is_err());
/// # Ok::<(), helix_trainer::helix::error::SimulatorError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NormalCommand {
    /// A registry command, with an optional count prefix.
    Registered {
        /// The command.
        command: RegisteredCommand,
        /// The count prefix, applied by the command's count behavior.
        count: Option<NonZeroUsize>,
    },
    /// A command that enters Insert mode.
    InsertEntry(InsertEntryCommand),
    /// `.`: repeat the last Insert session.
    Repeat {
        /// How many times to repeat it.
        count: Option<NonZeroUsize>,
    },
    /// `Q` or `q`.
    Macro(MacroOp),
    /// `f`, `F`, `t` or `T` with its character.
    Find {
        /// The motion.
        motion: FindMotion,
        /// The character searched for.
        ch: char,
        /// Which occurrence to land on.
        count: Option<NonZeroUsize>,
    },
    /// `G` with a line: go to line `count` (bare `G` does nothing). A counted
    /// `gg` stays the registered `gg`, which extends in Select mode.
    GotoLine {
        /// The 1-based line.
        count: Option<NonZeroUsize>,
    },
    /// `r<c>`: replace the selection's characters with `c`.
    Replace(char),
    /// `ms`, `md` or `mr` with their arguments.
    Surround(SurroundOp),
    /// `ma<c>` / `mi<c>`: select a text object.
    TextObject {
        /// Around or inside.
        scope: TextObjectScope,
        /// The object's key (`w`, `(`, ...).
        object: char,
        /// Which enclosing pair, or how many paragraphs; `w` and `W` have none.
        count: Option<NonZeroUsize>,
    },
    /// `"<reg>[count]<op>`: a register-scoped operation.
    Register {
        /// The register.
        register: Register,
        /// The operation, with the count of one that takes it.
        op: RegisterOp,
    },
    /// `s`, `S`, `K`, `Alt-K`, `/` or `?` with its typed pattern.
    Prompt {
        /// Which prompt.
        kind: PromptKind,
        /// The pattern, as typed.
        pattern: String,
    },
    /// A `:` command line.
    CommandLine(CommandLine),
    /// `Escape` in Normal mode.
    Escape,
}

impl NormalCommand {
    /// Parse a command string.
    ///
    /// # Errors
    ///
    /// [`SimulatorError::UnknownCommand`] for a string that names no command,
    /// [`SimulatorError::UnknownRegisterOp`] for a register prefix
    /// followed by an operation that does not use registers, and the
    /// [`CommandLineError`](crate::helix::error::CommandLineError) of a bad
    /// `:` command.
    pub fn parse(cmd: &str) -> Result<Self, SimulatorError> {
        if let Some(entry) = InsertEntryCommand::parse(cmd) {
            return Ok(Self::InsertEntry(entry));
        }
        if let Some((register, count, op)) = parse_register_command(cmd) {
            let register = Register::from(register);
            if let Some(op) = MacroOp::on_register(op, register, count) {
                return Ok(Self::Macro(op));
            }
            let op = RegisterOp::from_key(op).ok_or(SimulatorError::UnknownRegisterOp { op })?;
            return Ok(Self::Register {
                register,
                op: op.with_count(count),
            });
        }
        match parse_counted_command(cmd) {
            Some((count, base)) => Self::parse_counted(count, base),
            None => Self::parse_uncounted(cmd),
        }
    }

    fn parse_counted(count: NonZeroUsize, base: &str) -> Result<Self, SimulatorError> {
        Ok(Self::parse_uncounted(base)?.with_count(count))
    }

    /// The command as typed after the count prefix `count`.
    ///
    /// A command that has no use for a count is returned unchanged, as Helix ignores it:
    /// a count never rejects a command.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::helix::normal_command::NormalCommand;
    /// use std::num::NonZeroUsize;
    ///
    /// let three = NonZeroUsize::new(3).unwrap();
    /// assert_eq!(NormalCommand::parse("gg")?.with_count(three).to_string(), "3gg");
    /// assert_eq!(NormalCommand::parse("rx")?.with_count(three).to_string(), "rx");
    /// # Ok::<(), helix_trainer::helix::error::SimulatorError>(())
    /// ```
    #[must_use]
    pub fn with_count(self, count: NonZeroUsize) -> Self {
        if let Self::InsertEntry(entry) = self {
            return Self::InsertEntry(entry.with_count(count));
        }
        let count = Some(count);
        match self {
            Self::Registered { command, .. } => Self::Registered { command, count },
            Self::Find { motion, ch, .. } => Self::Find { motion, ch, count },
            Self::GotoLine { .. } => Self::GotoLine { count },
            Self::Surround(SurroundOp::Delete { pair, .. }) => {
                Self::Surround(SurroundOp::Delete { pair, count })
            }
            Self::Surround(SurroundOp::Replace { from, to, .. }) => {
                Self::Surround(SurroundOp::Replace { from, to, count })
            }
            Self::TextObject { scope, object, .. } if !matches!(object, 'w' | 'W') => {
                Self::TextObject {
                    scope,
                    object,
                    count,
                }
            }
            Self::Repeat { .. } => Self::Repeat { count },
            Self::Register { register, op } => Self::Register {
                register,
                op: op.with_count(count),
            },
            Self::Macro(MacroOp::Replay { register, .. }) => {
                Self::Macro(MacroOp::Replay { register, count })
            }
            other @ (Self::InsertEntry(_)
            | Self::Macro(MacroOp::ToggleRecording { .. })
            | Self::Replace(_)
            | Self::Surround(SurroundOp::Add(_))
            | Self::TextObject { .. }
            | Self::Prompt { .. }
            | Self::CommandLine(_)
            | Self::Escape) => other,
        }
    }

    fn parse_uncounted(cmd: &str) -> Result<Self, SimulatorError> {
        // `^` is the trainer's own spelling of `gs`, and only `gs` can be typed.
        let cmd = if cmd == CMD_GOTO_FIRST_NONBLANK {
            CMD_GOTO_FIRST_NONWHITESPACE
        } else {
            cmd
        };
        match cmd {
            CMD_REPEAT => return Ok(Self::Repeat { count: None }),
            CMD_ESCAPE => return Ok(Self::Escape),
            CMD_TOGGLE_MACRO_RECORDING => {
                return Ok(Self::Macro(MacroOp::ToggleRecording {
                    register: Register::MACRO,
                }));
            }
            CMD_REPLAY_MACRO => {
                return Ok(Self::Macro(MacroOp::Replay {
                    register: Register::MACRO,
                    count: None,
                }));
            }
            CMD_GOTO_LINE => return Ok(Self::GotoLine { count: None }),
            _ => {}
        }
        if let Some(entry) = InsertEntryCommand::parse(cmd) {
            return Ok(Self::InsertEntry(entry));
        }
        let chars: Vec<char> = cmd.chars().collect();
        match chars.as_slice() {
            ['r', ch] => return Ok(Self::Replace(*ch)),
            [key, ch] if let Some(motion) = FindMotion::from_key(*key) => {
                return Ok(Self::Find {
                    motion,
                    ch: *ch,
                    count: None,
                });
            }
            ['m', 's', ch] => return Ok(Self::Surround(SurroundOp::Add(*ch))),
            ['m', 'd', ch] => {
                return Ok(Self::Surround(SurroundOp::Delete {
                    pair: *ch,
                    count: None,
                }));
            }
            ['m', 'r', from, to] => {
                return Ok(Self::Surround(SurroundOp::Replace {
                    from: *from,
                    to: *to,
                    count: None,
                }));
            }
            ['m', 'a', object] => {
                return Ok(Self::TextObject {
                    scope: TextObjectScope::Around,
                    object: *object,
                    count: None,
                });
            }
            ['m', 'i', object] => {
                return Ok(Self::TextObject {
                    scope: TextObjectScope::Inside,
                    object: *object,
                    count: None,
                });
            }
            _ => {}
        }
        if cmd.starts_with(':') {
            return Ok(Self::CommandLine(CommandLine::parse(cmd)?));
        }
        if let Some((kind, pattern)) = PromptKind::strip_from(cmd) {
            return Ok(Self::Prompt {
                kind,
                pattern: pattern.to_string(),
            });
        }
        if PromptKind::ALL.iter().any(|kind| kind.command_id() == cmd) {
            return Err(SimulatorError::PatternRequired);
        }
        let awaits_argument = cmd == CMD_REPLACE
            || matches!(chars.as_slice(), [key] if FindMotion::from_key(*key).is_some());
        RegisteredCommand::lookup(cmd)
            .filter(|_| !awaits_argument)
            .map(|command| Self::Registered {
                command,
                count: None,
            })
            .ok_or_else(|| SimulatorError::UnknownCommand {
                command: bound(cmd),
            })
    }

    /// The count prefix, if the command carries one.
    #[must_use]
    pub fn count(&self) -> Option<NonZeroUsize> {
        match self {
            Self::Registered { count, .. }
            | Self::Find { count, .. }
            | Self::GotoLine { count }
            | Self::Repeat { count }
            | Self::Macro(MacroOp::Replay { count, .. })
            | Self::Surround(
                SurroundOp::Delete { count, .. } | SurroundOp::Replace { count, .. },
            )
            | Self::TextObject { count, .. } => *count,
            Self::InsertEntry(entry) => entry.count(),
            Self::Register { op, .. } => op.count(),
            Self::Macro(MacroOp::ToggleRecording { .. })
            | Self::Replace(_)
            | Self::Surround(SurroundOp::Add(_))
            | Self::Prompt { .. }
            | Self::CommandLine(_)
            | Self::Escape => None,
        }
    }

    /// The same command without its count prefix.
    #[must_use]
    pub fn uncounted(&self) -> Self {
        match self {
            Self::Registered { command, .. } => Self::Registered {
                command: *command,
                count: None,
            },
            Self::Find { motion, ch, .. } => Self::Find {
                motion: *motion,
                ch: *ch,
                count: None,
            },
            Self::GotoLine { .. } => Self::GotoLine { count: None },
            Self::InsertEntry(entry) => Self::InsertEntry(entry.uncounted()),
            Self::Repeat { .. } => Self::Repeat { count: None },
            Self::Macro(MacroOp::Replay { register, .. }) => Self::Macro(MacroOp::Replay {
                register: *register,
                count: None,
            }),
            Self::Surround(SurroundOp::Delete { pair, .. }) => Self::Surround(SurroundOp::Delete {
                pair: *pair,
                count: None,
            }),
            Self::Surround(SurroundOp::Replace { from, to, .. }) => {
                Self::Surround(SurroundOp::Replace {
                    from: *from,
                    to: *to,
                    count: None,
                })
            }
            Self::TextObject { scope, object, .. } => Self::TextObject {
                scope: *scope,
                object: *object,
                count: None,
            },
            Self::Register { register, op } => Self::Register {
                register: *register,
                op: op.with_count(None),
            },
            other => other.clone(),
        }
    }

    /// The review-card id of this command, or `None` when it makes no card
    /// (`Escape`).
    ///
    /// Counts, find arguments and prompt patterns are not part of the id.
    /// Every arm finishes through [`CommandId::from_action`], so the id
    /// grammar and its length cap stay in `ids`; the arms only pick the key
    /// that action sees.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::helix::normal_command::NormalCommand;
    ///
    /// let id = |cmd: &str| NormalCommand::parse(cmd).unwrap().command_id();
    /// assert_eq!(id("3fa").map(|id| id.into_string()), Some("f".to_string()));
    /// assert_eq!(id("/ foo").map(|id| id.into_string()), Some("/".to_string()));
    /// assert_eq!(id("Escape"), None);
    /// ```
    #[must_use]
    pub fn command_id(&self) -> Option<CommandId> {
        match self {
            Self::Registered { command, .. } => CommandId::from_action(command.key()),
            Self::InsertEntry(entry) => CommandId::from_action(&entry.uncounted().command()),
            Self::Repeat { .. } => CommandId::from_action(CMD_REPEAT),
            Self::Find { motion, .. } => CommandId::from_action(&motion.key().to_string()),
            Self::GotoLine { .. } => CommandId::from_action(CMD_GOTO_LINE),
            Self::Replace(_) => CommandId::from_action("r"),
            // Their ids keep the argument, so the canonical spelling is the key.
            Self::Surround(_)
            | Self::TextObject { .. }
            | Self::Register { .. }
            | Self::Macro(_) => CommandId::from_action(&self.uncounted().to_string()),
            Self::Prompt { kind, .. } => CommandId::from_action(&format!("{} ", kind.command_id())),
            Self::CommandLine(CommandLine::Goto(_)) => CommandId::from_action(":goto"),
            Self::Escape => None,
        }
    }

    /// The quest-matching form of this command: its canonical spelling, normalized.
    ///
    /// # Errors
    ///
    /// [`IdError`] when the spelling normalizes to nothing or is too long.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::helix::normal_command::NormalCommand;
    ///
    /// let command = NormalCommand::parse("\"ay")?;
    /// assert_eq!(command.normalized()?.as_str(), "\"y");
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn normalized(&self) -> Result<NormalizedCommand, IdError> {
        NormalizedCommand::from_raw(&self.to_string())
    }

    /// The keys that type this command: what a macro records for it.
    ///
    /// Typing them into an [`InputStateMachine`](crate::helix::keys::InputStateMachine)
    /// runs the same command.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::helix::keys::macro_text;
    /// use helix_trainer::helix::normal_command::NormalCommand;
    ///
    /// let keys = NormalCommand::parse("\"a3p")?.keys();
    /// assert_eq!(macro_text::encode(&keys), "\"a3p");
    /// # Ok::<(), helix_trainer::helix::error::SimulatorError>(())
    /// ```
    #[must_use]
    pub fn keys(&self) -> Vec<KeyEvent> {
        let mut keys = Vec::new();
        match self {
            Self::Registered { command, count } => {
                push_count(&mut keys, *count);
                keys.extend(command_keys(command.key()));
            }
            Self::InsertEntry(entry) => push_insert_entry(&mut keys, *entry),
            Self::Repeat { count } => {
                push_count(&mut keys, *count);
                keys.extend(command_keys(CMD_REPEAT));
            }
            Self::Macro(op) => {
                push_register(&mut keys, op.register(), Register::MACRO);
                if let MacroOp::Replay { count, .. } = op {
                    push_count(&mut keys, *count);
                }
                keys.extend(command_keys(op.key()));
            }
            Self::Find { motion, ch, count } => {
                push_count(&mut keys, *count);
                keys.extend([char_key(motion.key()), char_key(*ch)]);
            }
            Self::GotoLine { count } => {
                push_count(&mut keys, *count);
                keys.extend(command_keys(CMD_GOTO_LINE));
            }
            Self::Replace(ch) => keys.extend([char_key('r'), char_key(*ch)]),
            Self::Surround(SurroundOp::Add(ch)) => {
                keys.extend(['m', 's', *ch].map(char_key));
            }
            Self::Surround(SurroundOp::Delete { pair, count }) => {
                push_count(&mut keys, *count);
                keys.extend(['m', 'd', *pair].map(char_key));
            }
            Self::Surround(SurroundOp::Replace { from, to, count }) => {
                push_count(&mut keys, *count);
                keys.extend(['m', 'r', *from, *to].map(char_key));
            }
            Self::TextObject {
                scope,
                object,
                count,
            } => {
                push_count(&mut keys, *count);
                keys.extend(['m', scope.key(), *object].map(char_key));
            }
            Self::Register { register, op } => {
                keys.extend(['"', register.name()].map(char_key));
                push_count(&mut keys, op.count());
                keys.push(char_key(op.key()));
            }
            Self::Prompt { kind, pattern } => {
                keys.extend(command_keys(kind.command_id()));
                keys.extend(pattern.chars().map(char_key));
                keys.push(char_key('\n'));
            }
            Self::CommandLine(CommandLine::Goto(line)) => {
                keys.extend(format!(":goto {line}\n").chars().map(char_key));
            }
            Self::Escape => keys.extend(command_keys(CMD_ESCAPE)),
        }
        keys
    }
}

fn push_count(keys: &mut Vec<KeyEvent>, count: Option<NonZeroUsize>) {
    if let Some(count) = count {
        keys.extend(count.to_string().chars().map(char_key));
    }
}

/// `"<reg>`, unless `register` is the one the bare command already uses.
fn push_register(keys: &mut Vec<KeyEvent>, register: Register, bare: Register) {
    if register != bare {
        keys.extend(['"', register.name()].map(char_key));
    }
}

/// `[count]key`, a change into a named register as `"<reg>[count]c`.
fn push_insert_entry(keys: &mut Vec<KeyEvent>, entry: InsertEntryCommand) {
    let count = entry.count().filter(|&count| count != NonZeroUsize::MIN);
    if let InsertEntryCommand::Change { register, .. } = entry {
        push_register(keys, register, Register::Unnamed);
        push_count(keys, count);
        keys.extend(command_keys(CMD_CHANGE));
    } else {
        push_count(keys, count);
        keys.extend(command_keys(&entry.uncounted().command()));
    }
}

impl fmt::Display for NormalCommand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Registered { command, count } => {
                write_count(f, *count)?;
                f.write_str(command.key())
            }
            Self::InsertEntry(entry) => f.write_str(&entry.command()),
            Self::Repeat { count } => {
                write_count(f, *count)?;
                f.write_str(CMD_REPEAT)
            }
            Self::Macro(op) => {
                if op.register() != Register::MACRO {
                    write!(f, "{CMD_SELECT_REGISTER}{}", op.register())?;
                }
                if let MacroOp::Replay { count, .. } = op {
                    write_count(f, *count)?;
                }
                f.write_str(op.key())
            }
            Self::Find { motion, ch, count } => {
                write_count(f, *count)?;
                write!(f, "{}{ch}", motion.key())
            }
            Self::GotoLine { count } => {
                write_count(f, *count)?;
                f.write_str(CMD_GOTO_LINE)
            }
            Self::Replace(ch) => write!(f, "r{ch}"),
            Self::Surround(SurroundOp::Add(ch)) => write!(f, "ms{ch}"),
            Self::Surround(SurroundOp::Delete { pair, count }) => {
                write_count(f, *count)?;
                write!(f, "md{pair}")
            }
            Self::Surround(SurroundOp::Replace { from, to, count }) => {
                write_count(f, *count)?;
                write!(f, "mr{from}{to}")
            }
            Self::TextObject {
                scope,
                object,
                count,
            } => {
                write_count(f, *count)?;
                write!(f, "m{}{object}", scope.key())
            }
            Self::Register { register, op } => {
                write!(f, "{CMD_SELECT_REGISTER}{register}")?;
                write_count(f, op.count())?;
                write!(f, "{}", op.key())
            }
            Self::Prompt { kind, pattern } => write!(f, "{} {pattern}", kind.command_id()),
            Self::CommandLine(CommandLine::Goto(line)) => write!(f, ":goto {line}"),
            Self::Escape => f.write_str(CMD_ESCAPE),
        }
    }
}

fn write_count(f: &mut fmt::Formatter<'_>, count: Option<NonZeroUsize>) -> fmt::Result {
    match count {
        Some(count) => write!(f, "{count}"),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helix::keys::{HandlerResult, InputStateMachine, macro_text};
    use proptest::prelude::*;
    use std::assert_matches;

    fn nz(n: usize) -> NonZeroUsize {
        NonZeroUsize::new(n).unwrap()
    }

    fn registered(key: &str, count: Option<usize>) -> NormalCommand {
        NormalCommand::Registered {
            command: RegisteredCommand::lookup(key).expect("registered key"),
            count: count.map(nz),
        }
    }

    #[test]
    fn canonical_strings_round_trip() {
        for cmd in [
            "h", "3h", "gg", "3G", "G", "fa", "3fa", "Tz", "rx", "r\n", "msx", "mdx", "mr()",
            "maw", "mi(", "2mi(", "3map", "2mim", "2md(", "2mr([", "\"ay", "\"_d", "s foo",
            "/ a b", "Alt-K x", ":goto 3", "Escape", ".", "q", "Q", "3.", "2q", "o", "2o", "3O",
            "\"ac", "Alt-d", "Ctrl-r", "i", "A", "\"a2p", "\"a3P", "\"_2R", "\"a2c", "\"32p",
        ] {
            let command = NormalCommand::parse(cmd).unwrap_or_else(|e| panic!("{cmd}: {e}"));
            assert_eq!(command.to_string(), cmd, "{cmd}");
            assert_eq!(NormalCommand::parse(&command.to_string()).unwrap(), command);
        }
    }

    #[test]
    fn non_canonical_spellings_parse_to_the_canonical_command() {
        assert_eq!(NormalCommand::parse("3gg").unwrap().to_string(), "3gg");
        assert_eq!(NormalCommand::parse(":g 3").unwrap().to_string(), ":goto 3");
        assert_eq!(NormalCommand::parse("3i").unwrap().to_string(), "i");
    }

    #[test]
    fn a_count_never_rejects_a_command() {
        for (typed, canonical) in [
            ("3rx", "rx"),
            ("2maW", "maW"),
            ("3msx", "msx"),
            ("2miw", "miw"),
            ("2Q", "Q"),
            ("2Escape", "Escape"),
            ("2s foo", "s foo"),
            ("2:goto 3", ":goto 3"),
            ("2\"ay", "\"ay"),
            ("\"a2d", "\"ad"),
            ("2\"ap", "\"a2p"),
            ("2\"a3p", "\"a3p"),
            ("2\"ac", "\"a2c"),
            ("2\"a3c", "\"a3c"),
        ] {
            assert_eq!(NormalCommand::parse(typed).unwrap().to_string(), canonical);
        }
    }

    #[test]
    fn parse_rejects_what_the_simulator_rejected() {
        assert_matches!(
            NormalCommand::parse("no-such"),
            Err(SimulatorError::UnknownCommand { .. })
        );
        assert_matches!(
            NormalCommand::parse("\"az"),
            Err(SimulatorError::UnknownRegisterOp { op: 'z' })
        );
        assert!(NormalCommand::parse("\u{e9}").is_err());
        assert!(NormalCommand::parse("\"").is_err());
        assert!(NormalCommand::parse("\"aay").is_err());
        assert!(NormalCommand::parse(":nope").is_err());
        assert!(NormalCommand::parse("s").is_err());
    }

    /// The command a fresh machine runs for `keys`, at the last key and no earlier.
    fn retype(keys: &[KeyEvent]) -> Option<NormalCommand> {
        let mut machine = InputStateMachine::new();
        let (&last, prefix) = keys.split_last()?;
        for &key in prefix {
            if !matches!(machine.process_key(key), HandlerResult::Transition(_)) {
                return None;
            }
        }
        match machine.process_key(last) {
            HandlerResult::Execute(command) => Some(command),
            _ => None,
        }
    }

    #[test]
    fn keys_spell_counts_registers_and_prompts() {
        for (command, spelled) in [
            ("3gg", "3gg"),
            ("Alt-;", "<A-;>"),
            ("2\"ac", "\"a2c"),
            ("3Alt-c", "3<A-c>"),
            ("\"a3q", "\"a3q"),
            ("s a b", "sa<space>b<ret>"),
            ("Alt-K x", "<A-K>x<ret>"),
            (":goto 3", ":goto<space>3<ret>"),
            ("r\t", "r<tab>"),
            ("Ctrl-r", "<C-r>"),
        ] {
            let keys = NormalCommand::parse(command).unwrap().keys();
            assert_eq!(macro_text::encode(&keys), spelled, "{command:?}");
        }
    }

    #[test]
    fn typing_the_keys_of_every_registry_command_runs_it() {
        for meta in normal_registry().all_commands() {
            if let Ok(command @ NormalCommand::Registered { .. }) = NormalCommand::parse(meta.key())
            {
                assert_eq!(retype(&command.keys()), Some(command), "{:?}", meta.key());
            }
        }
    }

    /// Commands a player can type: only a find or `r` takes `Enter` and `Tab` as its
    /// argument, a text object is no letter or digit but `w`, `W`, `p` and `m`, and
    /// bare `G` is bound to nothing.
    fn is_typeable(command: &NormalCommand) -> bool {
        let printable = |chars: &[char]| !chars.iter().any(|c| c.is_control());
        match command {
            NormalCommand::Register { register, .. } => printable(&[register.name()]),
            NormalCommand::Macro(op) => printable(&[op.register().name()]),
            NormalCommand::InsertEntry(InsertEntryCommand::Change { register, .. }) => {
                printable(&[register.name()])
            }
            NormalCommand::Surround(SurroundOp::Add(ch)) => printable(&[*ch]),
            NormalCommand::Surround(SurroundOp::Delete { pair, .. }) => printable(&[*pair]),
            NormalCommand::Surround(SurroundOp::Replace { from, to, .. }) => {
                printable(&[*from, *to])
            }
            NormalCommand::TextObject { object, .. } => {
                matches!(object, 'w' | 'W' | 'p' | 'm')
                    || (printable(&[*object]) && !object.is_ascii_alphanumeric())
            }
            NormalCommand::Prompt { pattern, .. } => {
                printable(&pattern.chars().collect::<Vec<_>>())
            }
            NormalCommand::GotoLine { count } => count.is_some(),
            _ => true,
        }
    }

    #[test]
    fn a_key_that_waits_for_more_input_is_not_a_command() {
        for key in ["f", "F", "t", "T", "r"] {
            assert_matches!(
                NormalCommand::parse(key),
                Err(SimulatorError::UnknownCommand { .. }),
                "{key}"
            );
        }
        for key in ["/", "?", "K", "Alt-K"] {
            assert_matches!(
                NormalCommand::parse(key),
                Err(SimulatorError::PatternRequired),
                "{key}"
            );
        }
        assert_eq!(NormalCommand::parse("^"), NormalCommand::parse("gs"));
    }

    #[test]
    fn counts_are_exposed_and_removed() {
        let counted = registered("h", Some(3));
        assert_eq!(counted.count(), Some(nz(3)));
        assert_eq!(counted.uncounted(), registered("h", None));
        assert_eq!(NormalCommand::parse("2o").unwrap().count(), Some(nz(2)));
    }

    #[test]
    fn a_counted_match_command_shares_the_card_of_the_uncounted_one() {
        for (counted, plain) in [
            ("\"a2p", "\"ap"),
            ("\"a2c", "\"ac"),
            ("2mi(", "mi("),
            ("3maw", "maw"),
            ("2md(", "md("),
            ("2mr([", "mr(["),
        ] {
            let id = |cmd: &str| NormalCommand::parse(cmd).expect("command").command_id();
            assert!(id(plain).is_some(), "{plain}");
            assert_eq!(id(counted), id(plain), "{counted}");
        }
    }

    fn argument() -> impl Strategy<Value = char> {
        prop_oneof![
            prop::char::range('a', 'z'),
            Just('('),
            Just('"'),
            Just('\u{e9}'),
            Just('\u{1f600}'),
            Just(' '),
            Just('\n'),
            Just('\t'),
        ]
    }

    /// A text object as the input layer builds it: `w` and `W` drop the count.
    fn text_object(
        scope: TextObjectScope,
        object: char,
        count: Option<NonZeroUsize>,
    ) -> NormalCommand {
        let command = NormalCommand::TextObject {
            scope,
            object,
            count: None,
        };
        match count {
            Some(count) => command.with_count(count),
            None => command,
        }
    }

    fn command() -> impl Strategy<Value = NormalCommand> {
        let count = prop::option::of((1usize..=999).prop_map(nz));
        let motion = prop::sample::select(vec!['f', 'F', 't', 'T']);
        let key = prop::sample::select(vec![
            "h", "j", "w", "x", "d", "u", "Alt-d", "gg", "gh", "mm",
        ]);
        let register_op = prop::sample::select(register_ops().to_vec());
        let kind = prop::sample::select(PromptKind::ALL.to_vec());
        prop_oneof![
            (key, count.clone()).prop_map(|(key, count)| NormalCommand::Registered {
                command: RegisteredCommand::lookup(key).unwrap(),
                count,
            }),
            (motion, argument(), count.clone()).prop_map(|(key, ch, count)| {
                NormalCommand::Find {
                    motion: FindMotion::from_key(key).unwrap(),
                    ch,
                    count,
                }
            }),
            count
                .clone()
                .prop_map(|count| NormalCommand::GotoLine { count }),
            argument().prop_map(NormalCommand::Replace),
            argument().prop_map(|ch| NormalCommand::Surround(SurroundOp::Add(ch))),
            (argument(), count.clone()).prop_map(|(pair, count)| {
                NormalCommand::Surround(SurroundOp::Delete { pair, count })
            }),
            (argument(), argument(), count.clone()).prop_map(|(from, to, count)| {
                NormalCommand::Surround(SurroundOp::Replace { from, to, count })
            }),
            (any::<bool>(), argument(), count.clone()).prop_map(|(around, object, count)| {
                let scope = if around {
                    TextObjectScope::Around
                } else {
                    TextObjectScope::Inside
                };
                text_object(scope, object, count)
            }),
            (argument(), register_op, count).prop_map(|(register, op, count)| {
                let plain = NormalCommand::Register {
                    register: Register::from(register),
                    op,
                };
                count.map_or(plain.clone(), |count| plain.with_count(count))
            }),
            (kind, "[a-z ()]{1,8}")
                .prop_map(|(kind, pattern)| NormalCommand::Prompt { kind, pattern }),
            (1usize..=500).prop_map(|n| NormalCommand::CommandLine(CommandLine::Goto(n))),
        ]
    }

    fn replayable_forms() -> impl Strategy<Value = NormalCommand> {
        let fixed = prop::sample::select(vec![
            "i", "a", "I", "A", "o", "O", "c", "\"ac", "\"_c", ".", "q", "Q", "Alt-;", "Escape",
        ]);
        prop_oneof![
            command(),
            fixed.prop_map(|text| NormalCommand::parse(text).unwrap())
        ]
    }

    fn oracle_counts() -> [Option<NonZeroUsize>; 4] {
        [None, Some(nz(1)), Some(nz(2)), Some(nz(12))]
    }

    /// Every command shape the input layer builds, over the arguments that
    /// matter to the id grammar.
    fn exhaustive_commands() -> Vec<NormalCommand> {
        let mut all = vec![
            NormalCommand::Repeat { count: None },
            NormalCommand::Escape,
            NormalCommand::Macro(MacroOp::ToggleRecording {
                register: Register::MACRO,
            }),
            NormalCommand::Macro(MacroOp::Replay {
                register: Register::MACRO,
                count: None,
            }),
            NormalCommand::Macro(MacroOp::ToggleRecording {
                register: Register::from('a'),
            }),
            NormalCommand::Macro(MacroOp::Replay {
                register: Register::from('a'),
                count: None,
            }),
        ];
        for count in oracle_counts() {
            all.extend(
                normal_registry()
                    .all_commands()
                    .map(|meta| NormalCommand::Registered {
                        command: RegisteredCommand::lookup(meta.key()).unwrap(),
                        count,
                    }),
            );
            all.push(NormalCommand::GotoLine { count });
            for motion in ['f', 'F', 't', 'T'] {
                for ch in ['a', '=', ' '] {
                    all.push(NormalCommand::Find {
                        motion: FindMotion::from_key(motion).unwrap(),
                        ch,
                        count,
                    });
                }
            }
        }
        for count in [nz(1), nz(2), nz(12)] {
            all.push(NormalCommand::InsertEntry(InsertEntryCommand::OpenBelow {
                count,
            }));
            all.push(NormalCommand::InsertEntry(InsertEntryCommand::OpenAbove {
                count,
            }));
        }
        for entry in [
            InsertEntryCommand::Insert,
            InsertEntryCommand::Append,
            InsertEntryCommand::InsertLineStart,
            InsertEntryCommand::AppendLineEnd,
        ] {
            all.push(NormalCommand::InsertEntry(entry));
        }
        for count in [nz(1), nz(2), nz(12)] {
            all.push(NormalCommand::InsertEntry(
                InsertEntryCommand::ChangeNoYank { count },
            ));
            for register in [Register::Unnamed, '_'.into(), 'a'.into(), '%'.into()] {
                all.push(NormalCommand::InsertEntry(InsertEntryCommand::Change {
                    register,
                    count,
                }));
            }
        }
        for ch in ['x', ' ', '\u{e9}'] {
            all.push(NormalCommand::Replace(ch));
            all.push(NormalCommand::Surround(SurroundOp::Add(ch)));
            for count in oracle_counts() {
                all.push(NormalCommand::Surround(SurroundOp::Delete {
                    pair: ch,
                    count,
                }));
                all.push(NormalCommand::Surround(SurroundOp::Replace {
                    from: ch,
                    to: '(',
                    count,
                }));
            }
        }
        for scope in [TextObjectScope::Around, TextObjectScope::Inside] {
            for object in ['w', '(', 'm', '"'] {
                for count in oracle_counts() {
                    all.push(text_object(scope, object, count));
                }
            }
        }
        all.extend(register_commands());
        for kind in PromptKind::ALL {
            for pattern in [String::new(), "foo".to_string(), "x".repeat(70)] {
                all.push(NormalCommand::Prompt { kind, pattern });
            }
        }
        for line in [1, 3, 500] {
            all.push(NormalCommand::CommandLine(CommandLine::Goto(line)));
        }
        all
    }

    fn register_ops() -> [RegisterOp; 5] {
        ['y', 'p', 'P', 'R', 'd'].map(|key| RegisterOp::from_key(key).unwrap())
    }

    fn register_commands() -> Vec<NormalCommand> {
        let mut all = Vec::new();
        for op in register_ops() {
            for register in ['a', '_', '"', '%'] {
                let plain = NormalCommand::Register {
                    register: Register::from(register),
                    op,
                };
                all.push(plain.clone().with_count(nz(2)));
                all.push(plain);
            }
        }
        all
    }

    #[test]
    fn typed_ids_equal_the_string_derivation_for_every_command() {
        for command in exhaustive_commands() {
            let text = command.to_string();
            assert_eq!(
                command.command_id(),
                CommandId::from_action(&text),
                "{text:?}"
            );
            assert_eq!(
                command.normalized(),
                NormalizedCommand::from_raw(&text),
                "{text:?}"
            );
        }
    }

    #[test]
    fn typed_ids_equal_the_string_derivation_for_every_bundled_solution_token() {
        let scenarios = crate::config::ScenarioLoader::new()
            .load_from_embedded("en")
            .expect("embedded scenarios load");
        let mut checked = 0;
        for token in scenarios.iter().flat_map(|s| &s.solution.commands) {
            if let Ok(command) = NormalCommand::parse(token) {
                assert_eq!(
                    command.command_id(),
                    CommandId::from_action(token),
                    "{token:?}"
                );
                assert_eq!(
                    command.normalized(),
                    NormalizedCommand::from_raw(&command.to_string()),
                    "{token:?}"
                );
                checked += 1;
            }
        }
        assert!(checked > 0);
    }

    proptest! {
        #[test]
        fn typing_the_keys_runs_the_same_command(
            command in replayable_forms().prop_filter("typeable", is_typeable)
        ) {
            prop_assert_eq!(retype(&command.keys()), Some(command.clone()), "{}", command);
        }

        /// Canonical spellings only (`:g 3` or `3gg` are not canonical): the
        /// string is a rendering of the value and parses back to it.
        #[test]
        fn typed_ids_equal_the_string_derivation(command in replayable_forms()) {
            let text = command.to_string();
            prop_assert_eq!(command.command_id(), CommandId::from_action(&text), "{}", text);
            prop_assert_eq!(command.normalized(), NormalizedCommand::from_raw(&text), "{}", text);
        }

        #[test]
        fn display_then_parse_is_the_identity(command in command()) {
            let text = command.to_string();
            prop_assert_eq!(NormalCommand::parse(&text).unwrap(), command, "{}", text);
        }
    }
}
