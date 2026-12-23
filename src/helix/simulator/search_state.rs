//! Search state management for Helix simulator
//!
//! Provides search pattern storage and the match lookup of Helix's
//! `search_impl` for the search commands (/, ?, n, N, *, Alt-*).

use crate::helix::error::SimulatorError;
use helix_core::ropey::RopeSlice;
use helix_stdx::rope::{Config, Regex, RegexBuilder, RopeSliceExt};
use std::ops::Range;

/// Maximum pattern length (prevents regex `DoS` attacks)
const MAX_PATTERN_LENGTH: usize = 1000;

/// Compile `pattern` as Helix's regex prompt does with the default
/// `search.smart-case`: per-line anchors, and case-insensitive unless the
/// pattern contains an uppercase character.
///
/// Shared by search and the selection commands (`s`, `S`, `K`, `Alt-K`).
///
/// # Errors
///
/// Returns a [`SimulatorError`] if `pattern` is not a valid regex.
pub(crate) fn compile_smart_case(pattern: &str) -> Result<Regex, SimulatorError> {
    RegexBuilder::new()
        .syntax(
            Config::new()
                .multi_line(true)
                .case_insensitive(!pattern.chars().any(char::is_uppercase)),
        )
        .build(pattern)
        .map_err(|e| SimulatorError::invalid_pattern(&e))
}

/// Search direction for forward or backward search
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SearchDirection {
    /// Search forward from cursor (/)
    #[default]
    Forward,
    /// Search backward from cursor (?)
    Backward,
}

/// Search state for the editor
///
/// The pattern itself lives in the `/` register ([`Register::SEARCH`]); this
/// keeps the direction of the last `/` or `?` and the regex last compiled from
/// that register, so `n` does not rebuild it. Patterns match per line (`^` and
/// `$` anchor at line ends), as in Helix.
///
/// [`Register::SEARCH`]: crate::helix::Register::SEARCH
#[derive(Clone, Debug, Default)]
pub struct SearchState {
    /// Search direction (forward or backward)
    direction: SearchDirection,
    /// The text last compiled and its regex
    compiled: Option<(String, Regex)>,
}

impl SearchState {
    /// Create a new empty search state
    pub fn new() -> Self {
        Self::default()
    }

    /// Get the search direction
    pub fn direction(&self) -> SearchDirection {
        self.direction
    }

    /// Remember the direction of a `/` or `?` search
    pub(crate) fn set_direction(&mut self, direction: SearchDirection) {
        self.direction = direction;
    }

    /// Compile `pattern` for [`Self::find`], unless it is the one compiled last
    ///
    /// Compiles with Helix's default `search.smart-case`: a pattern without
    /// uppercase characters matches case-insensitively.
    ///
    /// # Errors
    ///
    /// Returns a [`SimulatorError`] if `pattern` exceeds the length limit or is
    /// not a valid regex.
    pub fn compile(&mut self, pattern: &str) -> Result<(), SimulatorError> {
        if self
            .compiled
            .as_ref()
            .is_some_and(|(compiled, _)| compiled == pattern)
        {
            return Ok(());
        }
        // Security: limit pattern length to prevent regex DoS
        if pattern.len() > MAX_PATTERN_LENGTH {
            return Err(SimulatorError::PatternTooLong {
                max: MAX_PATTERN_LENGTH,
            });
        }
        let regex = compile_smart_case(pattern)?;
        self.compiled = Some((pattern.to_string(), regex));
        Ok(())
    }

    /// Find the match Helix's `search_impl` would select, as a byte range
    ///
    /// Searching forward finds the first match that starts at or after the
    /// byte `from`; searching backward finds the last match that ends at or
    /// before it. With no match that way the search wraps around the
    /// document. `None` when nothing was compiled or there is no match at all.
    pub fn find(
        &self,
        text: RopeSlice,
        from: usize,
        direction: SearchDirection,
    ) -> Option<Range<usize>> {
        let (_, regex) = self.compiled.as_ref()?;
        let found = match direction {
            SearchDirection::Forward => regex
                .find(text.regex_input_at_bytes(from..))
                .or_else(|| regex.find(text.regex_input())),
            SearchDirection::Backward => regex
                .find_iter(text.regex_input_at_bytes(..from))
                .last()
                .or_else(|| regex.find_iter(text.regex_input_at_bytes(from..)).last()),
        };
        found.map(|found| found.start()..found.end())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use helix_core::Rope;
    use std::assert_matches;

    fn find(
        pattern: &str,
        text: &str,
        from: usize,
        direction: SearchDirection,
    ) -> Option<Range<usize>> {
        let mut state = SearchState::new();
        state.compile(pattern).unwrap();
        state.find(Rope::from_str(text).slice(..), from, direction)
    }

    #[test]
    fn a_new_state_searches_forward_and_finds_nothing() {
        let state = SearchState::new();
        assert_eq!(state.direction(), SearchDirection::Forward);
        assert_eq!(
            state.find(Rope::from_str("abc").slice(..), 0, SearchDirection::Forward),
            None
        );
    }

    #[test]
    fn compile_reports_an_invalid_regex() {
        assert_matches!(
            SearchState::new().compile("[invalid"),
            Err(SimulatorError::InvalidRegex(_))
        );
    }

    #[test]
    fn compile_limits_the_pattern_length() {
        let mut state = SearchState::new();
        assert!(state.compile(&"a".repeat(MAX_PATTERN_LENGTH)).is_ok());
        assert_matches!(
            state.compile(&"a".repeat(MAX_PATTERN_LENGTH + 1)),
            Err(SimulatorError::PatternTooLong {
                max: MAX_PATTERN_LENGTH
            })
        );
    }

    #[test]
    fn forward_finds_the_first_match_at_or_after_the_start() {
        let text = "foo bar foo baz foo";
        assert_eq!(find("foo", text, 0, SearchDirection::Forward), Some(0..3));
        assert_eq!(find("foo", text, 1, SearchDirection::Forward), Some(8..11));
        assert_eq!(
            find("foo", text, 12, SearchDirection::Forward),
            Some(16..19)
        );
    }

    #[test]
    fn forward_wraps_to_the_first_match() {
        assert_eq!(
            find("foo", "foo bar foo", 9, SearchDirection::Forward),
            Some(0..3)
        );
    }

    #[test]
    fn backward_finds_the_last_match_ending_at_or_before_the_start() {
        let text = "foo bar foo baz foo";
        assert_eq!(
            find("foo", text, 19, SearchDirection::Backward),
            Some(16..19)
        );
        assert_eq!(
            find("foo", text, 16, SearchDirection::Backward),
            Some(8..11)
        );
        assert_eq!(
            find("foo", text, 11, SearchDirection::Backward),
            Some(8..11)
        );
        assert_eq!(find("foo", text, 10, SearchDirection::Backward), Some(0..3));
    }

    #[test]
    fn backward_wraps_to_the_last_match() {
        let text = "foo bar foo baz foo";
        assert_eq!(find("foo", text, 3, SearchDirection::Backward), Some(0..3));
        assert_eq!(
            find("foo", text, 2, SearchDirection::Backward),
            Some(16..19)
        );
    }

    #[test]
    fn lowercase_pattern_is_case_insensitive() {
        assert_eq!(
            find("foo", "xx Foo", 0, SearchDirection::Forward),
            Some(3..6)
        );
    }

    #[test]
    fn pattern_with_uppercase_is_case_sensitive() {
        assert_eq!(
            find("Foo", "foo Foo", 0, SearchDirection::Forward),
            Some(4..7)
        );
        assert_eq!(find("Foo", "foo FOO", 0, SearchDirection::Forward), None);
    }

    #[test]
    fn anchors_match_at_line_ends() {
        let text = "ab\ncd\n";
        assert_eq!(find("$", text, 0, SearchDirection::Forward), Some(2..2));
        assert_eq!(find("^", text, 1, SearchDirection::Forward), Some(3..3));
    }

    #[test]
    fn a_pattern_without_a_match_finds_nothing() {
        assert_eq!(find("zzz", "abc", 0, SearchDirection::Forward), None);
        assert_eq!(find("zzz", "abc", 0, SearchDirection::Backward), None);
    }
}
