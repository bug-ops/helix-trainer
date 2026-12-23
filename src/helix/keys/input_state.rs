//! Runtime input state enum
//!
//! This module provides the runtime representation of input state, wrapping the typestate
//! pattern for runtime use while still benefiting from the type-safe design.

use std::num::NonZeroUsize;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::context::KeyContext;
use super::key_mapping::{Chord, apply_shift_rules, is_alt_gr};
use crate::grammar::find::FindMotion;
use crate::helix::normal_command::PromptKind;
use crate::helix::register::Register;

/// Runtime representation of input state
///
/// This enum wraps the typestate pattern for runtime use, allowing dynamic
/// dispatch while still benefiting from the type-safe design.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum InputState {
    /// No prefix, normal input mode
    #[default]
    Base,
    /// After 'g' - waiting for goto command second key
    GotoPending,
    /// After 'z' - waiting for view command second key
    ViewPending,
    /// After 'm' - waiting for match command second key
    MatchPending {
        /// Count typed before `m`.
        count: Option<NonZeroUsize>,
    },
    /// After 'ms' - waiting for surround add character
    SurroundAddPending,
    /// After 'md' - waiting for surround delete character
    SurroundDeletePending {
        /// Count typed before `m`.
        count: Option<NonZeroUsize>,
    },
    /// After 'mr' - waiting for surround replace from character
    SurroundReplaceFromPending {
        /// Count typed before `m`.
        count: Option<NonZeroUsize>,
    },
    /// After 'mr{char}' - waiting for surround replace to character
    SurroundReplaceToPending {
        /// Character being replaced.
        from_char: char,
        /// Count typed before `m`.
        count: Option<NonZeroUsize>,
    },
    /// After 'ma' - waiting for text object (around)
    TextObjectAroundPending {
        /// Count typed before `m`.
        count: Option<NonZeroUsize>,
    },
    /// After 'mi' - waiting for text object (inside)
    TextObjectInsidePending {
        /// Count typed before `m`.
        count: Option<NonZeroUsize>,
    },
    /// After 'f'/'F'/'t'/'T' - waiting for character
    FindCharPending {
        /// Which of `f`/`F`/`t`/`T` started the sequence.
        motion: FindMotion,
    },
    /// After `{n}f`/`{n}F`/`{n}t`/`{n}T` - waiting for character
    CountedFindCharPending {
        /// Which of `f`/`F`/`t`/`T` started the sequence.
        motion: FindMotion,
        /// Repeat count typed before the command.
        count: NonZeroUsize,
    },
    /// After `{n}g` - waiting for the second 'g'
    CountedGotoPending {
        /// Repeat count typed before `g`.
        count: NonZeroUsize,
    },
    /// After 'r' - waiting for replacement character
    ReplaceCharPending,
    /// After '"' - waiting for register character
    RegisterPending,
    /// After '"{register}' - waiting for operator character (y/p/P/R/d/c)
    RegisterOpPending {
        /// Register chosen after `"`.
        register: Register,
        /// Count typed after the register name.
        count: Option<NonZeroUsize>,
    },
    /// After ':' - accumulating a command-line buffer
    CommandLinePending {
        /// Text typed after `:` so far.
        buffer: String,
    },
    /// After a regex-prompt key - accumulating the pattern buffer
    RegexPromptPending {
        /// Which regex-taking command opened the prompt.
        kind: PromptKind,
        /// Pattern typed so far.
        buffer: String,
    },
    /// After digit 1-9 - building count prefix
    CountPending {
        /// Count accumulated from the digits typed so far.
        count: NonZeroUsize,
    },
    /// After '[' - waiting for unmatched previous command second key
    UnmatchedPrevPending,
    /// After ']' - waiting for unmatched next command second key
    UnmatchedNextPending,
    /// After `{n}[` - waiting for the second key
    CountedUnmatchedPrevPending {
        /// Count typed before `[`.
        count: NonZeroUsize,
    },
    /// After `{n}]` - waiting for the second key
    CountedUnmatchedNextPending {
        /// Count typed before `]`.
        count: NonZeroUsize,
    },
}

/// What one key press means to the state that receives it.
///
/// Live typing and macro replay both ask [`InputState::key_rule`], so a key means the same in both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRule {
    /// The state consumes this event: a character argument, prompt text or a named key.
    Take(KeyEvent),
    /// The state goes on waiting; the key means nothing to it.
    Ignore,
    /// The state takes commands: resolve the key as a command key.
    Command,
}

/// `key` as a typed character: Shift folded in, every modifier dropped.
fn typed_char(key: KeyEvent) -> KeyEvent {
    KeyEvent::new(apply_shift_rules(key).code, KeyModifiers::NONE)
}

/// As in `hx`, any character is the argument whatever its modifiers, `Tab` and `Enter` are
/// arguments too, and every other key acts as `Escape`.
fn argument_key(key: KeyEvent) -> KeyEvent {
    match key.code {
        KeyCode::Char(_) => typed_char(key),
        KeyCode::Tab | KeyCode::Enter => KeyEvent::new(key.code, KeyModifiers::NONE),
        _ => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
    }
}

/// A prompt takes plain and `AltGr` characters as text and every named key; other chords are
/// ignored.
fn prompt_key(key: KeyEvent) -> KeyRule {
    match key.code {
        KeyCode::Char(_)
            if Chord::of(key.modifiers) == Chord::Plain || is_alt_gr(key.modifiers) =>
        {
            KeyRule::Take(typed_char(key))
        }
        KeyCode::Char(_) => KeyRule::Ignore,
        _ => KeyRule::Take(key),
    }
}

impl InputState {
    /// What `key` means in this state.
    ///
    /// # Examples
    ///
    /// ```
    /// use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    /// use helix_trainer::helix::keys::{InputState, KeyRule};
    ///
    /// let chord = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::ALT);
    /// let plain = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
    ///
    /// assert_eq!(InputState::ReplaceCharPending.key_rule(chord), KeyRule::Take(plain));
    /// assert_eq!(InputState::Base.key_rule(chord), KeyRule::Command);
    /// ```
    #[must_use]
    pub fn key_rule(&self, key: KeyEvent) -> KeyRule {
        match self {
            Self::FindCharPending { .. }
            | Self::CountedFindCharPending { .. }
            | Self::ReplaceCharPending
            | Self::RegisterPending
            | Self::SurroundAddPending
            | Self::SurroundDeletePending { .. }
            | Self::SurroundReplaceFromPending { .. }
            | Self::SurroundReplaceToPending { .. }
            | Self::TextObjectAroundPending { .. }
            | Self::TextObjectInsidePending { .. } => KeyRule::Take(argument_key(key)),
            Self::CommandLinePending { .. } | Self::RegexPromptPending { .. } => prompt_key(key),
            Self::Base
            | Self::GotoPending
            | Self::CountedGotoPending { .. }
            | Self::ViewPending
            | Self::MatchPending { .. }
            | Self::CountPending { .. }
            | Self::RegisterOpPending { .. }
            | Self::UnmatchedPrevPending
            | Self::UnmatchedNextPending
            | Self::CountedUnmatchedPrevPending { .. }
            | Self::CountedUnmatchedNextPending { .. } => KeyRule::Command,
        }
    }

    /// Check if this is the base state
    pub fn is_base(&self) -> bool {
        matches!(self, Self::Base)
    }

    /// Check if this state is waiting for a character argument
    pub fn is_waiting_for_char(&self) -> bool {
        matches!(
            self,
            Self::FindCharPending { .. }
                | Self::CountedFindCharPending { .. }
                | Self::ReplaceCharPending
                | Self::SurroundAddPending
                | Self::SurroundDeletePending { .. }
                | Self::SurroundReplaceFromPending { .. }
                | Self::SurroundReplaceToPending { .. }
                | Self::RegisterPending
                | Self::RegisterOpPending { .. }
        )
    }

    /// Check if this state is a prefix state (waiting for more input)
    pub fn is_prefix_state(&self) -> bool {
        !matches!(self, Self::Base)
    }

    /// Which [`KeyContext`] this state's next keypress should be translated
    /// under, or `None` if this state consumes the next key literally and
    /// must never be translated by the keymap overlay.
    ///
    /// `CountPending` and `RegisterOpPending` map to [`KeyContext::Base`]:
    /// both dispatch through the same top-level `[keys.normal]` table as
    /// `Base` itself (a count prefix or a register selector doesn't change
    /// which command a key invokes, only how it's recorded). States that
    /// consume a literal character argument (find/replace targets,
    /// register names, surround/text-object characters, the command-line
    /// and regex-prompt buffers) return `None`.
    pub fn key_context(&self) -> Option<KeyContext> {
        match self {
            Self::Base | Self::CountPending { .. } | Self::RegisterOpPending { .. } => {
                Some(KeyContext::Base)
            }
            Self::GotoPending => Some(KeyContext::Goto),
            Self::ViewPending => Some(KeyContext::View),
            Self::MatchPending { .. } => Some(KeyContext::Match),
            Self::UnmatchedPrevPending | Self::CountedUnmatchedPrevPending { .. } => {
                Some(KeyContext::UnmatchedPrev)
            }
            Self::UnmatchedNextPending | Self::CountedUnmatchedNextPending { .. } => {
                Some(KeyContext::UnmatchedNext)
            }
            Self::SurroundAddPending
            | Self::SurroundDeletePending { .. }
            | Self::SurroundReplaceFromPending { .. }
            | Self::SurroundReplaceToPending { .. }
            | Self::TextObjectAroundPending { .. }
            | Self::TextObjectInsidePending { .. }
            | Self::FindCharPending { .. }
            | Self::CountedFindCharPending { .. }
            | Self::CountedGotoPending { .. }
            | Self::ReplaceCharPending
            | Self::RegisterPending
            | Self::CommandLinePending { .. }
            | Self::RegexPromptPending { .. } => None,
        }
    }

    /// Get the state name for display
    pub fn name(&self) -> &'static str {
        match self {
            Self::Base => "BASE",
            Self::GotoPending => "GOTO_PENDING",
            Self::ViewPending => "VIEW_PENDING",
            Self::MatchPending { .. } => "MATCH_PENDING",
            Self::SurroundAddPending => "SURROUND_ADD_PENDING",
            Self::SurroundDeletePending { .. } => "SURROUND_DELETE_PENDING",
            Self::SurroundReplaceFromPending { .. } => "SURROUND_REPLACE_FROM_PENDING",
            Self::SurroundReplaceToPending { .. } => "SURROUND_REPLACE_TO_PENDING",
            Self::TextObjectAroundPending { .. } => "TEXT_OBJECT_AROUND_PENDING",
            Self::TextObjectInsidePending { .. } => "TEXT_OBJECT_INSIDE_PENDING",
            Self::FindCharPending { .. } => "FIND_CHAR_PENDING",
            Self::CountedFindCharPending { .. } => "COUNTED_FIND_CHAR_PENDING",
            Self::CountedGotoPending { .. } => "COUNTED_GOTO_PENDING",
            Self::ReplaceCharPending => "REPLACE_CHAR_PENDING",
            Self::RegisterPending => "REGISTER_PENDING",
            Self::RegisterOpPending { .. } => "REGISTER_OP_PENDING",
            Self::CommandLinePending { .. } => "COMMAND_LINE_PENDING",
            Self::RegexPromptPending { .. } => "REGEX_PROMPT_PENDING",
            Self::CountPending { .. } => "COUNT_PENDING",
            Self::UnmatchedPrevPending => "UNMATCHED_PREV_PENDING",
            Self::UnmatchedNextPending => "UNMATCHED_NEXT_PENDING",
            Self::CountedUnmatchedPrevPending { .. } => "COUNTED_UNMATCHED_PREV_PENDING",
            Self::CountedUnmatchedNextPending { .. } => "COUNTED_UNMATCHED_NEXT_PENDING",
        }
    }
}

#[cfg(test)]
mod key_rule_tests {
    use super::*;
    use crate::helix::normal_command::PromptKind;

    const ALT_GR: KeyModifiers = KeyModifiers::CONTROL.union(KeyModifiers::ALT);

    fn event(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn take(code: KeyCode) -> KeyRule {
        KeyRule::Take(event(code, KeyModifiers::NONE))
    }

    fn argument_states() -> [InputState; 4] {
        [
            InputState::FindCharPending {
                motion: FindMotion::FIND_FORWARD,
            },
            InputState::ReplaceCharPending,
            InputState::RegisterPending,
            InputState::SurroundReplaceToPending {
                from_char: '(',
                count: None,
            },
        ]
    }

    fn prompts() -> [InputState; 2] {
        [
            InputState::CommandLinePending {
                buffer: String::new(),
            },
            InputState::RegexPromptPending {
                kind: PromptKind::Search,
                buffer: String::new(),
            },
        ]
    }

    #[test]
    fn an_argument_is_the_character_under_any_modifiers() {
        for state in argument_states() {
            for modifiers in [
                KeyModifiers::NONE,
                KeyModifiers::ALT,
                KeyModifiers::CONTROL,
                ALT_GR,
            ] {
                assert_eq!(
                    state.key_rule(event(KeyCode::Char('{'), modifiers)),
                    take(KeyCode::Char('{')),
                    "{state:?} {modifiers:?}"
                );
            }
        }
    }

    #[test]
    fn tab_and_enter_are_arguments_and_other_keys_escape() {
        for state in argument_states() {
            for code in [KeyCode::Tab, KeyCode::Enter] {
                assert_eq!(state.key_rule(event(code, KeyModifiers::ALT)), take(code));
            }
            for code in [
                KeyCode::Left,
                KeyCode::Backspace,
                KeyCode::F(5),
                KeyCode::Esc,
            ] {
                assert_eq!(
                    state.key_rule(event(code, KeyModifiers::NONE)),
                    take(KeyCode::Esc),
                    "{state:?} {code:?}"
                );
            }
        }
    }

    #[test]
    fn a_prompt_takes_plain_and_alt_gr_text_and_ignores_other_chords() {
        for state in prompts() {
            for modifiers in [KeyModifiers::NONE, ALT_GR] {
                assert_eq!(
                    state.key_rule(event(KeyCode::Char('@'), modifiers)),
                    take(KeyCode::Char('@'))
                );
            }
            for modifiers in [KeyModifiers::ALT, KeyModifiers::CONTROL] {
                assert_eq!(
                    state.key_rule(event(KeyCode::Char('a'), modifiers)),
                    KeyRule::Ignore
                );
            }
            assert_eq!(
                state.key_rule(event(KeyCode::Backspace, KeyModifiers::NONE)),
                take(KeyCode::Backspace)
            );
        }
    }

    #[test]
    fn a_typed_character_folds_shift() {
        assert_eq!(
            InputState::ReplaceCharPending.key_rule(event(KeyCode::Char('a'), KeyModifiers::SHIFT)),
            take(KeyCode::Char('A'))
        );
    }

    #[test]
    fn a_composed_character_stays_literal() {
        assert_eq!(
            InputState::ReplaceCharPending
                .key_rule(event(KeyCode::Char('\u{c7}'), KeyModifiers::NONE)),
            take(KeyCode::Char('\u{c7}'))
        );
    }

    #[test]
    fn command_states_leave_the_key_to_the_command_path() {
        for state in [
            InputState::Base,
            InputState::GotoPending,
            InputState::MatchPending { count: None },
            InputState::CountPending {
                count: NonZeroUsize::MIN,
            },
        ] {
            assert_eq!(
                state.key_rule(event(KeyCode::Char('x'), KeyModifiers::NONE)),
                KeyRule::Command,
                "{state:?}"
            );
        }
    }
}

#[cfg(test)]
mod key_context_tests {
    use super::*;

    #[test]
    fn base_and_count_and_register_op_map_to_base_context() {
        assert_eq!(InputState::Base.key_context(), Some(KeyContext::Base));
        assert_eq!(
            InputState::CountPending {
                count: NonZeroUsize::new(3).unwrap()
            }
            .key_context(),
            Some(KeyContext::Base)
        );
        assert_eq!(
            InputState::RegisterOpPending {
                register: Register::from('a'),
                count: None,
            }
            .key_context(),
            Some(KeyContext::Base)
        );
    }

    #[test]
    fn minor_mode_pending_states_map_to_their_context() {
        assert_eq!(
            InputState::GotoPending.key_context(),
            Some(KeyContext::Goto)
        );
        assert_eq!(
            InputState::ViewPending.key_context(),
            Some(KeyContext::View)
        );
        assert_eq!(
            InputState::MatchPending { count: None }.key_context(),
            Some(KeyContext::Match)
        );
        assert_eq!(
            InputState::UnmatchedPrevPending.key_context(),
            Some(KeyContext::UnmatchedPrev)
        );
        assert_eq!(
            InputState::UnmatchedNextPending.key_context(),
            Some(KeyContext::UnmatchedNext)
        );
    }

    #[test]
    fn literal_consuming_states_are_never_translated() {
        let literal_states = [
            InputState::SurroundAddPending,
            InputState::SurroundDeletePending { count: None },
            InputState::SurroundReplaceFromPending { count: None },
            InputState::SurroundReplaceToPending {
                from_char: '(',
                count: None,
            },
            InputState::TextObjectAroundPending { count: None },
            InputState::TextObjectInsidePending { count: None },
            InputState::FindCharPending {
                motion: FindMotion::FIND_FORWARD,
            },
            InputState::ReplaceCharPending,
            InputState::RegisterPending,
            InputState::CommandLinePending {
                buffer: String::new(),
            },
        ];
        for state in literal_states {
            assert_eq!(state.key_context(), None, "{state:?} must not translate");
        }
    }
}
