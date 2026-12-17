//! Scenario completion tracking and mastery system
//!
//! Prevents XP farming by tracking scenario mastery and scaling rewards.
//! Implements a three-tier mastery system: Learning → Proficient → Mastered

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::constants::{
    MASTERY_FACTOR_LEARNING, MASTERY_FACTOR_MASTERED, MASTERY_FACTOR_PROFICIENT,
    REPEAT_PENALTY_HEAVY, REPEAT_PENALTY_LIGHT, REPEAT_PENALTY_NONE,
};
use crate::ids::ScenarioId;
use crate::numeric::{Rounding, scale_u64};
use crate::time::{Moment, PlayerDay};

/// Maximum number of scenarios to track in history (prevents unbounded growth)
/// Current application has ~20 scenarios, this allows room for 500x growth
const MAX_SCENARIOS_TRACKED: usize = 10_000;

/// Scales base XP by a mastery and repeat multiplier, rounding to the nearest whole XP.
pub(crate) fn scale_xp(base_xp: u64, multiplier: f64) -> u64 {
    scale_u64(base_xp, multiplier, Rounding::Nearest)
}

/// Mastery level for a scenario based on performance history
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScenarioMastery {
    /// Still learning (< 3 attempts OR best score < 90)
    Learning,
    /// Proficient (3+ attempts AND best score >= 90)
    Proficient,
    /// Mastered (2+ perfect completions)
    Mastered,
}

impl ScenarioMastery {
    /// Get display name (alias for trait method)
    pub fn display_name(&self) -> &'static str {
        use super::traits::ProgressionTier;
        self.name()
    }

    /// Get emoji representation for UI display (convenience method)
    pub fn emoji(&self) -> &'static str {
        use super::traits::ProgressionTier;
        ProgressionTier::emoji(self)
    }

    /// Get XP reduction description (convenience method)
    pub fn xp_description(&self) -> &'static str {
        use super::traits::ProgressionTier;
        ProgressionTier::xp_description(self)
    }
}

impl super::traits::Modifier for ScenarioMastery {
    fn factor(&self) -> f64 {
        match self {
            ScenarioMastery::Learning => MASTERY_FACTOR_LEARNING,
            ScenarioMastery::Proficient => MASTERY_FACTOR_PROFICIENT,
            ScenarioMastery::Mastered => MASTERY_FACTOR_MASTERED,
        }
    }
}

impl super::traits::ProgressionTier for ScenarioMastery {
    fn name(&self) -> &'static str {
        match self {
            ScenarioMastery::Learning => "Learning",
            ScenarioMastery::Proficient => "Proficient",
            ScenarioMastery::Mastered => "Mastered",
        }
    }

    fn emoji(&self) -> &'static str {
        match self {
            ScenarioMastery::Learning => "🌱",
            ScenarioMastery::Proficient => "⭐",
            ScenarioMastery::Mastered => "🏆",
        }
    }

    fn tier_level(&self) -> u32 {
        match self {
            ScenarioMastery::Learning => 0,
            ScenarioMastery::Proficient => 1,
            ScenarioMastery::Mastered => 2,
        }
    }

    fn is_max_tier(&self) -> bool {
        matches!(self, ScenarioMastery::Mastered)
    }

    fn xp_description(&self) -> &'static str {
        match self {
            ScenarioMastery::Learning => "",
            ScenarioMastery::Proficient => "(-50% XP)",
            ScenarioMastery::Mastered => "(-80% XP)",
        }
    }
}

/// Whether a completion earned the full score, the action tolerance included.
///
/// Scenario history, profile counters and achievements all read this one value.
///
/// # Examples
///
/// ```
/// use helix_trainer::learning::CompletionQuality;
///
/// assert_eq!(CompletionQuality::from_score(100, 100), CompletionQuality::Perfect);
/// assert_eq!(CompletionQuality::from_score(90, 100), CompletionQuality::Imperfect);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionQuality {
    /// The score equals the maximum.
    Perfect,
    /// Points were lost.
    Imperfect,
}

impl CompletionQuality {
    /// The quality of a `score` out of `max_points`.
    #[must_use]
    pub fn from_score(score: u32, max_points: u32) -> Self {
        if score >= max_points {
            Self::Perfect
        } else {
            Self::Imperfect
        }
    }
}

/// Historical data for a single scenario
///
/// The counters are read through accessors: `perfect_count` and `attempts_today` never
/// exceed `attempts`, `first_attempt` is never later than `last_attempt`, and the mastery
/// level is derived from the counters. Loading an entry that breaks a rule repairs it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "ScenarioCompletionWire")]
pub struct ScenarioCompletion {
    scenario_id: ScenarioId,
    attempts: u32,
    best_score: u32,
    perfect_count: u32,
    total_xp_earned: u64,
    first_attempt: DateTime<Utc>,
    last_attempt: DateTime<Utc>,
    mastery_level: ScenarioMastery,
    attempts_today: u32,
    last_attempt_date: PlayerDay,
}

/// The persisted shape of a [`ScenarioCompletion`]; the stored mastery level is ignored.
#[derive(Deserialize)]
struct ScenarioCompletionWire {
    scenario_id: ScenarioId,
    attempts: u32,
    best_score: u32,
    perfect_count: u32,
    total_xp_earned: u64,
    first_attempt: DateTime<Utc>,
    last_attempt: DateTime<Utc>,
    attempts_today: u32,
    last_attempt_date: PlayerDay,
}

impl From<ScenarioCompletionWire> for ScenarioCompletion {
    fn from(wire: ScenarioCompletionWire) -> Self {
        let clamp_to_attempts = |counter: &'static str, value: u32| {
            if value > wire.attempts {
                tracing::warn!(
                    scenario = %wire.scenario_id,
                    counter,
                    value,
                    attempts = wire.attempts,
                    "Scenario history counter exceeds the attempts; clamped"
                );
            }
            value.min(wire.attempts)
        };
        let perfect_count = clamp_to_attempts("perfect_count", wire.perfect_count);
        let attempts_today = clamp_to_attempts("attempts_today", wire.attempts_today);
        if wire.first_attempt > wire.last_attempt {
            tracing::warn!(
                scenario = %wire.scenario_id,
                "First attempt is later than the last one; lowered"
            );
        }
        let mut completion = Self {
            first_attempt: wire.first_attempt.min(wire.last_attempt),
            scenario_id: wire.scenario_id,
            attempts: wire.attempts,
            best_score: wire.best_score,
            perfect_count,
            total_xp_earned: wire.total_xp_earned,
            last_attempt: wire.last_attempt,
            mastery_level: ScenarioMastery::Learning,
            attempts_today,
            last_attempt_date: wire.last_attempt_date,
        };
        completion.update_mastery();
        completion
    }
}

impl ScenarioCompletion {
    /// Create new completion record for first attempt
    ///
    /// # Examples
    ///
    /// ```
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// use helix_trainer::ids::ScenarioId;
    /// use helix_trainer::learning::ScenarioCompletion;
    ///
    /// let id = ScenarioId::parse("delete_line_001")?;
    /// let completion = ScenarioCompletion::new(id, 80, helix_trainer::learning::CompletionQuality::Imperfect, 40, now);
    /// assert_eq!(completion.attempts(), 1);
    /// assert_eq!(completion.best_score(), 80);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    pub fn new(
        scenario_id: ScenarioId,
        score: u32,
        quality: CompletionQuality,
        xp_earned: u64,
        now: Moment,
    ) -> Self {
        let mut completion = Self {
            scenario_id,
            attempts: 0,
            best_score: 0,
            perfect_count: 0,
            total_xp_earned: 0,
            first_attempt: now.instant(),
            last_attempt: now.instant(),
            mastery_level: ScenarioMastery::Learning,
            attempts_today: 0,
            last_attempt_date: now.day(),
        };

        // Record the first attempt
        completion.record_attempt(score, quality, xp_earned, now);
        completion
    }

    /// Scenario this record belongs to.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.scenario_id().to_string(), "test");
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn scenario_id(&self) -> &ScenarioId {
        &self.scenario_id
    }

    /// Total attempts.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.attempts(), 1);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn attempts(&self) -> u32 {
        self.attempts
    }

    /// Highest score reached.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.best_score(), 100);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn best_score(&self) -> u32 {
        self.best_score
    }

    /// Number of full-score completions, at most [`Self::attempts`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.perfect_count(), 1);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn perfect_count(&self) -> u32 {
        self.perfect_count
    }

    /// XP awarded across all attempts.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.total_xp_earned(), 50);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn total_xp_earned(&self) -> u64 {
        self.total_xp_earned
    }

    /// When the scenario was first attempted.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.first_attempt(), now.instant());
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn first_attempt(&self) -> DateTime<Utc> {
        self.first_attempt
    }

    /// When the scenario was last attempted.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.last_attempt(), now.instant());
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn last_attempt(&self) -> DateTime<Utc> {
        self.last_attempt
    }

    /// Mastery tier derived from the counters.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.mastery_level(), ScenarioMastery::Learning);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn mastery_level(&self) -> ScenarioMastery {
        self.mastery_level
    }

    /// Attempts made on [`Self::last_attempt_date`], at most [`Self::attempts`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.attempts_today(), 1);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn attempts_today(&self) -> u32 {
        self.attempts_today
    }

    /// Player day of the last attempt, used to detect the day change.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::ids::ScenarioId;
    /// # use helix_trainer::learning::{CompletionQuality, ScenarioCompletion, ScenarioMastery};
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// # let id = ScenarioId::parse("test")?;
    /// let completion = ScenarioCompletion::new(id, 100, CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.last_attempt_date(), now.day());
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    #[must_use]
    pub fn last_attempt_date(&self) -> PlayerDay {
        self.last_attempt_date
    }

    /// Record a new attempt and update mastery
    ///
    /// # Examples
    ///
    /// ```
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// use helix_trainer::ids::ScenarioId;
    /// use helix_trainer::learning::ScenarioCompletion;
    ///
    /// let mut completion = ScenarioCompletion::new(ScenarioId::parse("test")?, 80, helix_trainer::learning::CompletionQuality::Imperfect, 40, now);
    /// completion.record_attempt(100, helix_trainer::learning::CompletionQuality::Perfect, 50, now);
    /// assert_eq!(completion.attempts(), 2);
    /// assert_eq!(completion.best_score(), 100);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    pub fn record_attempt(
        &mut self,
        score: u32,
        quality: CompletionQuality,
        xp_earned: u64,
        now: Moment,
    ) {
        // Single `now` read shared with check_and_reset_daily (previously two independent
        // Utc::now() calls, which could straddle a midnight boundary); this also fixes a
        // latent race where the daily counter reset used a different instant than the attempt.
        self.check_and_reset_daily(&now);

        // Update counters using saturating arithmetic
        self.attempts = self.attempts.saturating_add(1);
        self.attempts_today = self.attempts_today.saturating_add(1);
        self.best_score = self.best_score.max(score);
        if quality == CompletionQuality::Perfect {
            self.perfect_count = self.perfect_count.saturating_add(1);
        }
        self.total_xp_earned = self.total_xp_earned.saturating_add(xp_earned);
        self.last_attempt = now.instant();

        // Update mastery level
        self.update_mastery();
    }

    /// Calculate the XP multiplier of an attempt made on `today`
    ///
    /// # Examples
    ///
    /// ```
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// use helix_trainer::ids::ScenarioId;
    /// use helix_trainer::learning::ScenarioCompletion;
    ///
    /// let completion = ScenarioCompletion::new(ScenarioId::parse("test")?, 50, helix_trainer::learning::CompletionQuality::Imperfect, 25, now);
    /// // Second attempt today (after construction)
    /// assert_eq!(completion.xp_multiplier(completion.last_attempt_date()), 0.7);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    pub fn xp_multiplier(&self, today: PlayerDay) -> f64 {
        self.mastery_factor() * self.repeat_penalty(today)
    }

    /// Get XP multiplier from mastery level only
    ///
    /// Returns factor based on mastery: Learning = 1.0, Proficient = 0.5, Mastered = 0.2
    pub fn mastery_factor(&self) -> f64 {
        use super::traits::Modifier;
        self.mastery_level.factor()
    }

    /// Get XP multiplier from session repeat penalty only
    ///
    /// Returns factor based on the attempts already made on `today`:
    /// 1st = 1.0, 2nd-3rd = 0.7, 4th+ = 0.3
    pub fn repeat_penalty(&self, today: PlayerDay) -> f64 {
        let attempts_today = if today > self.last_attempt_date {
            0
        } else {
            self.attempts_today
        };
        match attempts_today {
            0 => REPEAT_PENALTY_NONE,
            1 | 2 => REPEAT_PENALTY_LIGHT,
            _ => REPEAT_PENALTY_HEAVY,
        }
    }

    /// Update mastery level based on current stats
    fn update_mastery(&mut self) {
        self.mastery_level = if self.perfect_count >= 2 {
            ScenarioMastery::Mastered
        } else if self.attempts >= 3 && self.best_score >= 90 {
            ScenarioMastery::Proficient
        } else {
            ScenarioMastery::Learning
        };
    }

    /// Reset daily attempt counter if new day
    fn check_and_reset_daily(&mut self, now: &Moment) {
        let today = now.day();
        if today > self.last_attempt_date {
            self.attempts_today = 0;
            self.last_attempt_date = today;
        }
    }
}

/// Manager for all scenario completion history
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScenarioHistory {
    completions: HashMap<ScenarioId, ScenarioCompletion>,
}

impl ScenarioHistory {
    /// Create new history tracker
    pub fn new() -> Self {
        Self {
            completions: HashMap::new(),
        }
    }

    /// Clamps every stored attempt day implausibly far ahead of `today` back to `today`.
    pub fn clamp_future_days(&mut self, today: PlayerDay) {
        for completion in self.completions.values_mut() {
            completion.last_attempt_date = completion.last_attempt_date.clamp_ahead(today);
        }
    }

    /// Get completion record for scenario (None if never attempted)
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::ids::ScenarioId;
    /// use helix_trainer::learning::ScenarioHistory;
    ///
    /// let history = ScenarioHistory::new();
    /// assert!(history.get(&ScenarioId::parse("test")?).is_none());
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    pub fn get(&self, scenario_id: &ScenarioId) -> Option<&ScenarioCompletion> {
        self.completions.get(scenario_id)
    }

    /// Iterate over every recorded scenario completion.
    ///
    /// Used to compute cross-scenario aggregates (e.g. the overall attempt
    /// time span) that can't be derived from a single [`Self::get`] lookup.
    ///
    /// # Examples
    ///
    /// ```
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// use helix_trainer::ids::ScenarioId;
    /// use helix_trainer::learning::ScenarioHistory;
    ///
    /// let mut history = ScenarioHistory::new();
    /// history.record_completion(&ScenarioId::parse("a")?, 100, helix_trainer::learning::CompletionQuality::Perfect, 50, now);
    /// history.record_completion(&ScenarioId::parse("b")?, 80, helix_trainer::learning::CompletionQuality::Imperfect, 40, now);
    /// assert_eq!(history.iter().count(), 2);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    pub fn iter(&self) -> impl Iterator<Item = &ScenarioCompletion> {
        self.completions.values()
    }

    /// Record a scenario completion with score and base XP
    ///
    /// Returns actual XP awarded after mastery scaling
    ///
    /// # Examples
    ///
    /// ```
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// use helix_trainer::ids::ScenarioId;
    /// use helix_trainer::learning::ScenarioHistory;
    ///
    /// let mut history = ScenarioHistory::new();
    /// let xp = history.record_completion(&ScenarioId::parse("test")?, 100, helix_trainer::learning::CompletionQuality::Perfect, 50, now);
    /// assert_eq!(xp, 50); // First attempt, full XP
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    pub fn record_completion(
        &mut self,
        scenario_id: &ScenarioId,
        score: u32,
        quality: CompletionQuality,
        base_xp: u64,
        now: Moment,
    ) -> u64 {
        if self.is_full_for(scenario_id) {
            return 0;
        }

        // Calculate multiplier BEFORE recording (to get current state)
        let multiplier = self
            .completions
            .get(scenario_id)
            .map_or(1.0, |c| c.xp_multiplier(now.day())); // First attempt = full XP

        let actual_xp = scale_xp(base_xp, multiplier);
        self.record_unscaled(scenario_id, score, quality, actual_xp, now);
        actual_xp
    }

    /// Record a completion that earned exactly `xp`, with no mastery or repeat scaling
    pub(crate) fn record_unscaled(
        &mut self,
        scenario_id: &ScenarioId,
        score: u32,
        quality: CompletionQuality,
        xp: u64,
        now: Moment,
    ) {
        if self.is_full_for(scenario_id) {
            return;
        }
        self.completions
            .entry(scenario_id.clone())
            .and_modify(|c| c.record_attempt(score, quality, xp, now))
            .or_insert_with(|| {
                ScenarioCompletion::new(scenario_id.clone(), score, quality, xp, now)
            });
    }

    /// Whether a new scenario no longer fits (defense in depth; the library is far smaller)
    fn is_full_for(&self, scenario_id: &ScenarioId) -> bool {
        !self.completions.contains_key(scenario_id)
            && self.completions.len() >= MAX_SCENARIOS_TRACKED
    }

    /// Get mastery statistics (count per level)
    ///
    /// # Examples
    ///
    /// ```
    /// # let now = helix_trainer::time::Moment::new(chrono::DateTime::UNIX_EPOCH, helix_trainer::time::Zone::Fixed(chrono::Offset::fix(&chrono::Utc)));
    /// use helix_trainer::ids::ScenarioId;
    /// use helix_trainer::learning::ScenarioHistory;
    ///
    /// let mut history = ScenarioHistory::new();
    /// history.record_completion(&ScenarioId::parse("test1")?, 100, helix_trainer::learning::CompletionQuality::Perfect, 50, now);
    /// history.record_completion(&ScenarioId::parse("test2")?, 80, helix_trainer::learning::CompletionQuality::Imperfect, 40, now);
    ///
    /// let stats = history.mastery_stats();
    /// assert_eq!(stats.learning, 2);
    /// assert_eq!(stats.proficient, 0);
    /// assert_eq!(stats.mastered, 0);
    /// # Ok::<(), helix_trainer::ids::IdError>(())
    /// ```
    pub fn mastery_stats(&self) -> MasteryStats {
        let mut stats = MasteryStats::default();

        for completion in self.completions.values() {
            match completion.mastery_level {
                ScenarioMastery::Learning => stats.learning = stats.learning.saturating_add(1),
                ScenarioMastery::Proficient => {
                    stats.proficient = stats.proficient.saturating_add(1);
                }
                ScenarioMastery::Mastered => stats.mastered = stats.mastered.saturating_add(1),
            }
        }

        stats
    }
}

/// Statistics about scenario mastery levels
#[derive(Debug, Clone, Default)]
pub struct MasteryStats {
    /// Scenarios still being learned.
    pub learning: u32,
    /// Scenarios completed often enough to earn reduced XP.
    pub proficient: u32,
    /// Scenarios mastered, with the strongest XP reduction.
    pub mastered: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::sid;

    #[test]
    fn test_new_completion_initializes_correctly() {
        let completion = ScenarioCompletion::new(
            sid("test_scenario"),
            85,
            crate::learning::CompletionQuality::Imperfect,
            42,
            crate::testing::moment(Utc::now()),
        );

        assert_eq!(completion.scenario_id.as_str(), "test_scenario");
        assert_eq!(completion.attempts, 1);
        assert_eq!(completion.best_score, 85);
        assert_eq!(completion.perfect_count, 0);
        assert_eq!(completion.total_xp_earned, 42);
        assert_eq!(completion.mastery_level, ScenarioMastery::Learning);
        assert_eq!(completion.attempts_today, 1);
    }

    #[test]
    fn test_mastery_progression_to_proficient() {
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            85,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(Utc::now()),
        );

        // Need 3+ attempts AND 90+ score for proficient
        assert_eq!(completion.mastery_level, ScenarioMastery::Learning);

        completion.record_attempt(
            92,
            crate::learning::CompletionQuality::Imperfect,
            45,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.mastery_level, ScenarioMastery::Learning); // Only 2 attempts

        completion.record_attempt(
            95,
            crate::learning::CompletionQuality::Imperfect,
            47,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.mastery_level, ScenarioMastery::Proficient); // 3 attempts + 95 score
        assert_eq!(completion.attempts, 3);
        assert_eq!(completion.best_score, 95);
    }

    #[test]
    fn test_mastery_progression_to_mastered() {
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );

        assert_eq!(completion.perfect_count, 1);
        assert_eq!(completion.mastery_level, ScenarioMastery::Learning); // Need 2 perfect

        completion.record_attempt(
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.perfect_count, 2);
        assert_eq!(completion.mastery_level, ScenarioMastery::Mastered);
    }

    #[test]
    fn test_xp_multiplier_learning_phase() {
        let completion = ScenarioCompletion::new(
            sid("test"),
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(Utc::now()),
        );
        // After new(), attempts_today = 1, so next call gets session penalty
        assert_eq!(completion.xp_multiplier(completion.last_attempt_date), 0.7); // Second attempt today (1.0 * 0.7)
    }

    #[test]
    fn test_xp_multiplier_session_penalty() {
        // Use scores < 90 to avoid triggering proficiency (needs 90+ AND 3+ attempts)
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(Utc::now()),
        );

        // First attempt already recorded in new(), attempts_today = 1
        assert_eq!(completion.attempts_today, 1);
        assert_eq!(completion.mastery_level, ScenarioMastery::Learning);
        assert_eq!(completion.xp_multiplier(completion.last_attempt_date), 0.7); // Second today (1.0 * 0.7)

        completion.record_attempt(
            85,
            crate::learning::CompletionQuality::Imperfect,
            35,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.attempts_today, 2);
        assert_eq!(completion.mastery_level, ScenarioMastery::Learning);
        assert_eq!(completion.xp_multiplier(completion.last_attempt_date), 0.7); // Third today (1.0 * 0.7)

        completion.record_attempt(
            88,
            crate::learning::CompletionQuality::Imperfect,
            30,
            crate::testing::moment(Utc::now()),
        ); // Keep < 90 to stay in learning
        assert_eq!(completion.attempts_today, 3);
        assert_eq!(completion.mastery_level, ScenarioMastery::Learning);
        assert_eq!(completion.xp_multiplier(completion.last_attempt_date), 0.3); // Fourth today (1.0 * 0.3)
    }

    #[test]
    fn test_xp_multiplier_mastered() {
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        completion.record_attempt(
            100,
            crate::learning::CompletionQuality::Perfect,
            10,
            crate::testing::moment(Utc::now()),
        ); // Now mastered (2 perfect)

        assert_eq!(completion.mastery_level, ScenarioMastery::Mastered);
        // attempts_today = 2, so session_mult = 0.7
        // mastery_mult = 0.2
        // total = 0.2 * 0.7 = 0.14
        let multiplier = completion.xp_multiplier(completion.last_attempt_date);
        assert!((multiplier - 0.14).abs() < 0.001); // Allow small floating point error
    }

    #[test]
    fn test_scenario_history_first_completion() {
        let mut history = ScenarioHistory::new();

        let xp = history.record_completion(
            &sid("test"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(xp, 50); // First attempt, full XP

        let completion = history.get(&sid("test")).unwrap();
        assert_eq!(completion.attempts, 1);
        assert_eq!(completion.best_score, 100);
        assert_eq!(completion.total_xp_earned, 50);
    }

    #[test]
    fn test_scenario_history_repeated_completions() {
        let mut history = ScenarioHistory::new();

        // First attempt (creates new completion with attempts_today=1)
        let xp1 = history.record_completion(
            &sid("test"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(xp1, 50); // Full XP (first attempt gets 1.0 multiplier)

        // Second attempt (attempts_today=1 before call, session_mult=0.7, still learning)
        let xp2 = history.record_completion(
            &sid("test"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(xp2, 35); // 50 * 0.7 = 35 (session penalty)

        // Third attempt
        // After 2nd completion: perfect_count=2 (Mastered!), attempts_today=2
        // multiplier = mastery(0.2) * session(2->0.7) = 0.14
        // XP = 50 * 0.14 = 7.0 (rounded)
        let xp3 = history.record_completion(
            &sid("test"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(xp3, 7);
    }

    #[test]
    fn test_scenario_history_mastery_stats() {
        let mut history = ScenarioHistory::new();

        // Create scenarios at different mastery levels
        history.record_completion(
            &sid("learning1"),
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(Utc::now()),
        );
        history.record_completion(
            &sid("learning2"),
            50,
            crate::learning::CompletionQuality::Imperfect,
            25,
            crate::testing::moment(Utc::now()),
        );

        history.record_completion(
            &sid("proficient"),
            90,
            crate::learning::CompletionQuality::Imperfect,
            45,
            crate::testing::moment(Utc::now()),
        );
        history.record_completion(
            &sid("proficient"),
            92,
            crate::learning::CompletionQuality::Imperfect,
            23,
            crate::testing::moment(Utc::now()),
        ); // 2nd attempt
        history.record_completion(
            &sid("proficient"),
            95,
            crate::learning::CompletionQuality::Imperfect,
            24,
            crate::testing::moment(Utc::now()),
        ); // 3rd attempt -> proficient

        history.record_completion(
            &sid("mastered"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        history.record_completion(
            &sid("mastered"),
            100,
            crate::learning::CompletionQuality::Perfect,
            10,
            crate::testing::moment(Utc::now()),
        ); // 2nd perfect -> mastered

        let stats = history.mastery_stats();
        assert_eq!(stats.learning, 2);
        assert_eq!(stats.proficient, 1);
        assert_eq!(stats.mastered, 1);
    }

    #[test]
    fn test_saturating_arithmetic_prevents_overflow() {
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            100,
            crate::learning::CompletionQuality::Perfect,
            u64::MAX - 100,
            crate::testing::moment(Utc::now()),
        );

        // Should not panic on overflow (note: new() already added some XP)
        completion.record_attempt(
            80,
            crate::learning::CompletionQuality::Imperfect,
            1000,
            crate::testing::moment(Utc::now()),
        ); // Use non-perfect to avoid mastery
        assert_eq!(completion.total_xp_earned, u64::MAX);

        completion.attempts = u32::MAX;
        completion.attempts_today = u32::MAX;
        completion.record_attempt(
            80,
            crate::learning::CompletionQuality::Imperfect,
            100,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.attempts, u32::MAX);
        assert_eq!(completion.attempts_today, u32::MAX);
    }

    #[test]
    fn test_scenario_mastery_display_methods() {
        assert_eq!(ScenarioMastery::Learning.emoji(), "🌱");
        assert_eq!(ScenarioMastery::Proficient.emoji(), "⭐");
        assert_eq!(ScenarioMastery::Mastered.emoji(), "🏆");

        assert_eq!(ScenarioMastery::Learning.display_name(), "Learning");
        assert_eq!(ScenarioMastery::Proficient.display_name(), "Proficient");
        assert_eq!(ScenarioMastery::Mastered.display_name(), "Mastered");

        assert_eq!(ScenarioMastery::Learning.xp_description(), "");
        assert_eq!(ScenarioMastery::Proficient.xp_description(), "(-50% XP)");
        assert_eq!(ScenarioMastery::Mastered.xp_description(), "(-80% XP)");
    }

    #[test]
    fn test_best_score_tracking() {
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            70,
            crate::learning::CompletionQuality::Imperfect,
            35,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.best_score, 70);

        completion.record_attempt(
            85,
            crate::learning::CompletionQuality::Imperfect,
            42,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.best_score, 85);

        completion.record_attempt(
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(Utc::now()),
        ); // Lower score
        assert_eq!(completion.best_score, 85); // Should stay at max
    }

    #[test]
    fn test_perfect_count_tracking() {
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            95,
            crate::learning::CompletionQuality::Imperfect,
            47,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.perfect_count, 0);

        completion.record_attempt(
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.perfect_count, 1);

        completion.record_attempt(
            98,
            crate::learning::CompletionQuality::Imperfect,
            49,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.perfect_count, 1); // No change

        completion.record_attempt(
            100,
            crate::learning::CompletionQuality::Perfect,
            10,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(completion.perfect_count, 2);
    }

    #[test]
    fn test_history_get_nonexistent_scenario() {
        let history = ScenarioHistory::new();
        assert!(history.get(&sid("nonexistent")).is_none());
    }

    #[test]
    fn test_empty_history_stats() {
        let history = ScenarioHistory::new();
        let stats = history.mastery_stats();
        assert_eq!(stats.learning, 0);
        assert_eq!(stats.proficient, 0);
        assert_eq!(stats.mastered, 0);
    }

    #[test]
    fn test_bounded_hashmap_respects_limit() {
        let mut history = ScenarioHistory::new();

        // Fill to just below limit
        for i in 0..MAX_SCENARIOS_TRACKED {
            history.record_completion(
                &sid(&format!("scenario_{i}")),
                100,
                crate::learning::CompletionQuality::Perfect,
                50,
                crate::testing::moment(Utc::now()),
            );
        }

        assert_eq!(history.completions.len(), MAX_SCENARIOS_TRACKED);

        // Try to add one more - should be rejected
        let xp = history.record_completion(
            &sid("overflow_scenario"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        assert_eq!(xp, 0); // Returns 0 when at capacity
        assert_eq!(history.completions.len(), MAX_SCENARIOS_TRACKED); // No growth

        // Existing scenarios should still update
        let xp2 = history.record_completion(
            &sid("scenario_0"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Utc::now()),
        );
        assert!(xp2 > 0); // Still gets XP for existing scenario
    }

    #[test]
    fn test_check_and_reset_daily_honors_injected_now() {
        let day_one = DateTime::parse_from_rfc3339("2026-01-15T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let day_two = day_one + chrono::Duration::days(1);

        let mut completion = ScenarioCompletion::new(
            sid("test"),
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(day_one),
        );
        assert_eq!(completion.attempts_today, 1);

        completion.record_attempt(
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(day_one),
        );
        assert_eq!(
            completion.attempts_today, 2,
            "same day must accumulate, not reset"
        );

        completion.record_attempt(
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(day_two),
        );
        assert_eq!(
            completion.attempts_today, 1,
            "crossing the injected day boundary must reset the daily counter"
        );
    }

    /// #660: the daily bucket rolls over at the player's local midnight, not UTC's.
    #[test]
    fn daily_bucket_rolls_over_at_local_midnight() {
        use crate::time::Zone;
        use chrono::FixedOffset;

        let west = Zone::Fixed(FixedOffset::east_opt(-8 * 3600).unwrap());
        let at = |rfc3339: &str| {
            Moment::new(
                DateTime::parse_from_rfc3339(rfc3339)
                    .unwrap()
                    .with_timezone(&Utc),
                west,
            )
        };

        // 15:30 local; 16:30 local the same evening is already the next UTC date.
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            at("2026-01-15T23:30:00Z"),
        );
        completion.record_attempt(
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            at("2026-01-16T00:30:00Z"),
        );
        assert_eq!(completion.attempts_today, 2, "still the same local day");

        // 09:00 local the next day.
        completion.record_attempt(
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            at("2026-01-16T17:00:00Z"),
        );
        assert_eq!(completion.attempts_today, 1, "a new local day resets");
    }

    /// FR-003: a stored day after today counts as today and never moves backward.
    #[test]
    fn a_later_stored_day_is_never_reset_or_rewound() {
        let now = DateTime::parse_from_rfc3339("2026-01-15T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let mut completion = ScenarioCompletion::new(
            sid("test"),
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(now),
        );
        let tomorrow = completion.last_attempt_date;
        completion.last_attempt_date = PlayerDay::from_ymd(2026, 1, 16).unwrap();
        assert!(completion.last_attempt_date > tomorrow);

        completion.record_attempt(
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(now),
        );

        assert_eq!(completion.attempts_today, 2);
        assert_eq!(
            completion.last_attempt_date,
            PlayerDay::from_ymd(2026, 1, 16).unwrap()
        );
    }

    /// FR-003: attempt days beyond today + 2 clamp to today; today + 2 is kept.
    #[test]
    fn test_clamp_future_days_boundary() {
        use crate::time::{Clock, FakeClock};

        let clock = FakeClock::at("2026-01-15T12:00:00Z");
        let today = clock.player_day();
        let mut history = ScenarioHistory::new();
        for (id, ahead) in [("near", 2), ("far", 3)] {
            let sid = crate::testing::sid(id);
            let _ = history.record_completion(
                &sid,
                100,
                crate::learning::CompletionQuality::Perfect,
                10,
                clock.moment(),
            );
            let day = PlayerDay::from_date(today.date() + chrono::Days::new(ahead));
            history.completions.get_mut(&sid).unwrap().last_attempt_date = day;
        }

        history.clamp_future_days(today);

        let near = history.get(&crate::testing::sid("near")).unwrap();
        let far = history.get(&crate::testing::sid("far")).unwrap();
        assert_eq!(near.last_attempt_date.days_since(today), 2);
        assert_eq!(far.last_attempt_date, today);
    }

    fn stored(attempts: u32, perfect_count: u32, attempts_today: u32) -> ScenarioCompletion {
        serde_json::from_value(serde_json::json!({
            "scenario_id": "test",
            "attempts": attempts,
            "best_score": 100,
            "perfect_count": perfect_count,
            "total_xp_earned": 80,
            "first_attempt": "2026-01-12T10:00:00Z",
            "last_attempt": "2026-01-10T10:00:00Z",
            "mastery_level": "Mastered",
            "attempts_today": attempts_today,
            "last_attempt_date": "2026-01-10"
        }))
        .expect("entry loads")
    }

    #[test]
    fn loading_repairs_counters_and_timestamps_and_derives_mastery() {
        let completion = stored(1, 7, 9);

        assert_eq!(completion.perfect_count(), 1);
        assert_eq!(completion.attempts_today(), 1);
        assert_eq!(completion.first_attempt(), completion.last_attempt());
        assert_eq!(completion.mastery_level(), ScenarioMastery::Learning);
    }

    #[test]
    fn serialized_entry_keeps_the_mastery_key() {
        let json = serde_json::to_value(stored(2, 2, 0)).expect("serialize");

        assert_eq!(json["mastery_level"], "Mastered");
    }
}
