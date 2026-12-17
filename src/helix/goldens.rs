//! The golden table and the known divergences: what the differential runs against
//! a real `hx` compare with.
//!
//! One TOML table holds every recorded case. The library differential test
//! replays them in the simulator, and `examples/hx_differential.rs` replays
//! them in a live `hx` through tmux to report drift and to regenerate the
//! expected text. This module is the shared model of both.

use super::{AnyModeSimulator, Language, error::SimulatorError};
use crate::grammar::commands::{CMD_CHANGE, CMD_DELETE_SELECTION, CMD_ESCAPE};
use crate::ids::ScenarioId;
use serde::{Deserialize, Serialize};

/// What is typed after a case's keys to make their effect visible.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Probe {
    /// `c @ Escape`: the selection the keys left behind is replaced by `@`.
    Selection,
    /// `d`: the selection the keys left behind is deleted.
    Delete,
    /// Nothing: the text as the keys left it.
    None,
}

impl Probe {
    /// The keys of this probe, in typing order.
    pub fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Selection => &[CMD_CHANGE, "@", CMD_ESCAPE],
            Self::Delete => &[CMD_DELETE_SELECTION],
            Self::None => &[],
        }
    }
}

/// One recorded case: a document, the keys typed into it, and the text `hx`
/// ended up with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoldenCase {
    /// Unique name of the case.
    pub id: String,
    /// The document the keys start from.
    pub text: String,
    /// Language of the document; selects the file extension in `hx`.
    pub language: Language,
    /// Keys in the simulator's command spelling (`"Escape"`, `"Ctrl-w"`,
    /// `"/ pattern"` for a prompt, `"3o"` for a counted command).
    pub keys: Vec<String>,
    /// The probe typed after `keys`.
    pub probe: Probe,
    /// The document as `hx` left it.
    pub expected: String,
}

impl GoldenCase {
    /// Run the case in the simulator and return the resulting document.
    ///
    /// # Errors
    ///
    /// Returns the first [`SimulatorError`] a key produces.
    pub fn simulate(&self) -> Result<String, SimulatorError> {
        let mut sim = AnyModeSimulator::new(self.text.clone()).with_language(self.language);
        for key in self
            .keys
            .iter()
            .map(String::as_str)
            .chain(self.probe.keys().iter().copied())
        {
            sim.execute_command(key)?;
        }
        Ok(sim.display().content())
    }
}

/// Every golden case, as stored in `hx_goldens.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoldenTable {
    /// The cases, in file order.
    #[serde(rename = "case")]
    pub cases: Vec<GoldenCase>,
}

impl GoldenTable {
    /// Parse the table from its TOML text.
    ///
    /// # Errors
    ///
    /// Returns the TOML error when the text is not a valid table.
    pub fn parse(source: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(source)
    }

    /// The table as TOML text, the inverse of [`Self::parse`].
    ///
    /// # Errors
    ///
    /// Returns the TOML error when a value cannot be written.
    pub fn render(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }
}

/// One scenario whose solution is allowed to end differently in `hx`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownDivergence {
    /// The scenario that diverges.
    pub id: ScenarioId,
    /// What differs and why it is accepted.
    pub reason: String,
    /// The issue that tracks removing the divergence.
    pub issue: String,
}

/// The allowlist of `hx_known_divergences.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownDivergences {
    #[serde(default, rename = "divergence")]
    entries: Vec<KnownDivergence>,
}

/// What one replayed scenario means for the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict<'a> {
    /// `hx` and the simulator agree and nothing says otherwise.
    Agrees,
    /// They differ as the allowlist says.
    Known(&'a KnownDivergence),
    /// They differ and no entry explains it.
    Unexplained,
    /// They agree, so the entry has to go.
    Stale(&'a KnownDivergence),
}

impl Verdict<'_> {
    /// Whether this verdict fails the run.
    #[must_use]
    pub fn is_failure(self) -> bool {
        matches!(self, Self::Unexplained | Self::Stale(_))
    }
}

impl KnownDivergences {
    /// Parse the allowlist from its TOML text.
    ///
    /// # Errors
    ///
    /// Returns the TOML error when the text is not a valid allowlist.
    pub fn parse(source: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(source)
    }

    /// Judge the scenario `id`, whose two results were equal or not.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::helix::goldens::{KnownDivergences, Verdict};
    /// use helix_trainer::ids::ScenarioId;
    ///
    /// let known = KnownDivergences::default();
    /// let id = ScenarioId::parse("delete_line_001")?;
    /// assert_eq!(known.judge(&id, false), Verdict::Unexplained);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn judge(&self, id: &ScenarioId, agrees: bool) -> Verdict<'_> {
        match (self.entries.iter().find(|entry| &entry.id == id), agrees) {
            (None, true) => Verdict::Agrees,
            (None, false) => Verdict::Unexplained,
            (Some(entry), true) => Verdict::Stale(entry),
            (Some(entry), false) => Verdict::Known(entry),
        }
    }

    /// Entries naming none of the `replayed` scenarios; each is stale.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::helix::goldens::KnownDivergences;
    ///
    /// let known = KnownDivergences::parse(
    ///     "[[divergence]]\nid = \"gone\"\nreason = \"r\"\nissue = \"#1\"\n",
    /// )?;
    /// assert_eq!(known.unmatched(&[]).count(), 1);
    /// # Ok::<(), toml::de::Error>(())
    /// ```
    pub fn unmatched<'a>(
        &'a self,
        replayed: &'a [ScenarioId],
    ) -> impl Iterator<Item = &'a KnownDivergence> {
        self.entries
            .iter()
            .filter(|entry| !replayed.contains(&entry.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_allowlist_explains_only_a_difference_of_a_listed_scenario() {
        let known =
            KnownDivergences::parse("[[divergence]]\nid = \"a\"\nreason = \"r\"\nissue = \"#1\"\n")
                .unwrap();
        let (listed, other) = (
            ScenarioId::parse("a").unwrap(),
            ScenarioId::parse("b").unwrap(),
        );
        assert_eq!(known.judge(&other, true), Verdict::Agrees);
        assert_eq!(known.judge(&other, false), Verdict::Unexplained);
        std::assert_matches!(known.judge(&listed, false), Verdict::Known(_));
        assert!(known.judge(&listed, true).is_failure());
        assert_eq!(known.unmatched(std::slice::from_ref(&other)).count(), 1);
        assert_eq!(known.unmatched(std::slice::from_ref(&listed)).count(), 0);
    }

    #[test]
    fn the_committed_allowlist_parses() {
        let source = include_str!("simulator/tests/hx_known_divergences.toml");
        KnownDivergences::parse(source).unwrap();
    }

    #[test]
    fn a_table_round_trips_through_toml() {
        let table = GoldenTable {
            cases: vec![GoldenCase {
                id: "x".to_string(),
                text: "ab\n".to_string(),
                language: Language::Rs,
                keys: vec!["l".to_string(), "Escape".to_string()],
                probe: Probe::Selection,
                expected: "a@\n".to_string(),
            }],
        };
        assert_eq!(GoldenTable::parse(&table.render().unwrap()).unwrap(), table);
    }

    #[test]
    fn simulate_appends_the_probe() {
        let case = GoldenCase {
            id: "x".to_string(),
            text: "ab".to_string(),
            language: Language::Rs,
            keys: vec!["l".to_string()],
            probe: Probe::Delete,
            expected: "a".to_string(),
        };
        assert_eq!(case.simulate().unwrap(), "a");
    }
}
