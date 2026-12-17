//! Scenario completion service
//!
//! Handles XP calculation, mastery tracking, and FSRS recording

use crate::config::{Difficulty, Scenario};
use crate::constants::{FLASH_TIME_RATIO, SPEED_DEMON_TIME_RATIO};
use crate::game::{Feedback, Scorer, UserAction};
use crate::gamification::{
    AchievementEngine, AchievementId, FirstOfDay, UserProfile, XPCalculator, XPComponents,
    speed_time_ratio,
};
use crate::ids::{CommandId, ScenarioId};
use crate::learning::{
    AttemptOutcome, CompletionQuality, MasteryLevel, PerformanceTracker, ReferenceTime,
    ScenarioCompletion, ScenarioMastery, Scheduler,
};
use crate::time::Moment;
use std::num::NonZeroUsize;
use std::time::Duration;

/// Result of completing a scenario
#[derive(Debug, Clone)]
pub struct CompletionResult {
    /// Itemised XP breakdown (base, bonuses) before mastery scaling.
    pub xp_components: XPComponents,
    /// XP actually awarded after mastery scaling.
    pub actual_xp: u64,
    /// Mastery tier of the scenario after this completion was recorded.
    pub mastery_level: ScenarioMastery,
    /// Multiplier the mastery tier applied to the base XP.
    pub mastery_multiplier: f64,
    /// Whether the awarded XP raised the player's level.
    pub leveled_up: bool,
}

/// Result of recording a scenario completion and scaling its XP by mastery
///
/// Fields are a mix of post-recording values (`actual_xp`, `mastery_level`)
/// and pre-recording values (`applied_multiplier`, `applied_mastery_factor`,
/// `applied_repeat_penalty`), each documented individually below to avoid
/// ambiguity.
#[derive(Debug, Clone)]
pub struct XPScalingResult {
    /// XP actually awarded for this completion, after mastery/repeat scaling;
    /// reflects the post-recording state
    pub actual_xp: u64,
    /// Mastery level *after* recording this completion, for display purposes
    pub mastery_level: ScenarioMastery,
    /// Combined multiplier (`applied_mastery_factor * applied_repeat_penalty`)
    /// that was applied to this completion, captured *before* recording
    pub applied_multiplier: f64,
    /// Mastery-level XP factor that was applied to this completion,
    /// captured *before* recording
    pub applied_mastery_factor: f64,
    /// Session repeat-penalty factor that was applied to this completion,
    /// captured *before* recording
    pub applied_repeat_penalty: f64,
}

/// What a scenario completion earned that the player should be told about.
///
/// The game layer reports the event; the UI decides how to show it (it converts
/// each into its notification type).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompletionEvent {
    /// An achievement was unlocked.
    AchievementUnlocked {
        /// The achievement that was unlocked.
        id: AchievementId,
    },
    /// The account level went up.
    LevelUp {
        /// The level reached.
        new_level: u32,
    },
}

/// Everything a finished scenario contributes to the player's progress.
///
/// Training and arcade build it the same way, so one solution scores, rates and practices
/// identically in both modes.
///
/// # Examples
///
/// ```
/// use helix_trainer::config::ScenarioLoader;
/// use helix_trainer::game::services::CompletionRecord;
/// use helix_trainer::learning::CompletionQuality;
/// use std::time::Duration;
///
/// let scenarios = ScenarioLoader::new().load_from_embedded("en")?;
/// let record = CompletionRecord::new(&scenarios[0], &[], Duration::from_secs(1));
/// assert_eq!(record.quality(), CompletionQuality::Perfect);
/// # Ok::<(), helix_trainer::error::UserError>(())
/// ```
#[derive(Debug, Clone)]
pub struct CompletionRecord {
    scenario_id: ScenarioId,
    score: u32,
    quality: CompletionQuality,
    commands: Vec<CommandId>,
    action_count: u32,
    reference: ReferenceTime,
    difficulty: Option<Difficulty>,
    duration: Duration,
}

impl CompletionRecord {
    /// Score `actions` against `scenario`; no actions count as one.
    #[must_use]
    pub fn new(scenario: &Scenario, actions: &[UserAction], duration: Duration) -> Self {
        let scoring = &scenario.scoring;
        let taken = NonZeroUsize::new(actions.len()).unwrap_or(NonZeroUsize::MIN);
        let score = Scorer::score(scoring, taken);
        Self {
            scenario_id: scenario.id.clone(),
            score,
            quality: CompletionQuality::from_score(score, scoring.max_points),
            commands: actions
                .iter()
                .filter_map(|action| action.command_id().cloned())
                .collect(),
            action_count: u32::try_from(actions.len()).unwrap_or(u32::MAX),
            reference: ReferenceTime::for_optimal_actions(scoring.optimal_count),
            difficulty: scenario.metadata.difficulty,
            duration,
        }
    }

    /// The completed scenario.
    #[must_use]
    pub fn scenario_id(&self) -> &ScenarioId {
        &self.scenario_id
    }

    /// Whether the score is the maximum.
    #[must_use]
    pub fn quality(&self) -> CompletionQuality {
        self.quality
    }

    /// Time the scenario took.
    #[must_use]
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Review cards of the actions, in order; typed text and arguments yield none.
    #[must_use]
    pub fn commands(&self) -> &[CommandId] {
        &self.commands
    }
}

/// How a completion's XP is derived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompletionXp {
    /// Training: `base_xp` scaled by the scenario's mastery and repeat penalty.
    ScaledByHistory {
        /// XP before scaling.
        base_xp: u64,
    },
    /// Arcade: exactly this much.
    Fixed(u64),
}

/// What recording a completion changed.
#[derive(Debug, Clone)]
pub struct CompletionOutcome {
    /// XP awarded and the scaling that produced it.
    pub scaling: XPScalingResult,
    /// Whether that XP raised the account level.
    pub leveled_up: bool,
    /// Commands whose mastery rose, in first-use order.
    pub mastery_changes: Vec<(CommandId, MasteryLevel)>,
    /// Achievements the completion unlocked.
    pub achievements: Vec<CompletionEvent>,
}

/// Service for scenario completion operations
pub struct ScenarioCompletionService;

impl ScenarioCompletionService {
    /// Calculate XP components from scenario feedback (pure function)
    #[must_use]
    pub fn calculate_xp_components(feedback: &Feedback, first_of_day: FirstOfDay) -> XPComponents {
        XPCalculator::training_xp_components(
            feedback.score,
            CompletionQuality::from_score(feedback.score, feedback.max_points),
            first_of_day,
        )
    }

    /// Apply a finished scenario to the player's progress, for training and arcade alike.
    ///
    /// In order: scenario history, XP, completion counters, speed and difficulty, executed
    /// commands, review cards, and achievements last so they see every counter.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::config::ScenarioLoader;
    /// # use helix_trainer::game::services::{CompletionRecord, CompletionXp, ScenarioCompletionService};
    /// # use helix_trainer::gamification::UserProfile;
    /// # use helix_trainer::learning::{PerformanceTracker, Scheduler};
    /// # use std::time::Duration;
    /// # let now = helix_trainer::time::Moment::new(helix_trainer::time::Timestamp::UNIX_EPOCH, helix_trainer::time::Zone::UTC);
    /// let scenarios = ScenarioLoader::new().load_from_embedded("en")?;
    /// let record = CompletionRecord::new(&scenarios[0], &[], Duration::from_secs(5));
    /// let mut tracker = PerformanceTracker::new();
    /// let mut profile = UserProfile::new();
    /// let outcome = ScenarioCompletionService::record(
    ///     &mut profile,
    ///     &Scheduler::new(),
    ///     &mut tracker,
    ///     &record,
    ///     CompletionXp::Fixed(10),
    ///     now,
    /// );
    /// assert_eq!(outcome.scaling.actual_xp, 10);
    /// # Ok::<(), helix_trainer::error::UserError>(())
    /// ```
    pub fn record(
        profile: &mut UserProfile,
        scheduler: &Scheduler,
        tracker: &mut PerformanceTracker,
        record: &CompletionRecord,
        xp: CompletionXp,
        now: Moment,
    ) -> CompletionOutcome {
        let scaling = Self::record_history(profile, record, xp, now);
        let leveled_up = profile.add_xp(scaling.actual_xp);
        profile.record_scenario_completed(record.quality);
        Self::track_speed_and_difficulty(profile, record.duration, record.difficulty);
        profile.add_commands_executed(record.action_count);
        let outcome = if record.score > 0 {
            AttemptOutcome::Succeeded
        } else {
            AttemptOutcome::Failed
        };
        let mastery_changes = Self::rate_commands(scheduler, tracker, record, outcome);
        let achievements = AchievementEngine::check_and_unlock(profile, tracker)
            .into_iter()
            .map(|id| CompletionEvent::AchievementUnlocked { id })
            .collect();

        CompletionOutcome {
            scaling,
            leveled_up,
            mastery_changes,
            achievements,
        }
    }

    /// Rate the commands of a scenario the player did not solve.
    ///
    /// Returns the mastery changes; nothing else about the player changes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use helix_trainer::config::ScenarioLoader;
    /// # use helix_trainer::game::services::{CompletionRecord, ScenarioCompletionService};
    /// # use helix_trainer::learning::{PerformanceTracker, Scheduler};
    /// # use std::time::Duration;
    /// let scenarios = ScenarioLoader::new().load_from_embedded("en")?;
    /// let record = CompletionRecord::new(&scenarios[0], &[], Duration::from_secs(5));
    /// let mut tracker = PerformanceTracker::new();
    /// let changes =
    ///     ScenarioCompletionService::record_failure(&Scheduler::new(), &mut tracker, &record);
    /// assert!(changes.is_empty());
    /// # Ok::<(), helix_trainer::error::UserError>(())
    /// ```
    pub fn record_failure(
        scheduler: &Scheduler,
        tracker: &mut PerformanceTracker,
        record: &CompletionRecord,
    ) -> Vec<(CommandId, MasteryLevel)> {
        Self::rate_commands(scheduler, tracker, record, AttemptOutcome::Failed)
    }

    fn rate_commands(
        scheduler: &Scheduler,
        tracker: &mut PerformanceTracker,
        record: &CompletionRecord,
        outcome: AttemptOutcome,
    ) -> Vec<(CommandId, MasteryLevel)> {
        scheduler.record_scenario_commands_with_mastery(
            tracker,
            &record.commands,
            record.duration,
            outcome,
            record.reference,
        )
    }

    /// Write the scenario history, returning the XP it grants
    fn record_history(
        profile: &mut UserProfile,
        record: &CompletionRecord,
        xp: CompletionXp,
        now: Moment,
    ) -> XPScalingResult {
        let id = &record.scenario_id;
        // Capture multipliers BEFORE recording (what will be applied)
        let (mastery_factor, repeat_penalty) = match xp {
            CompletionXp::ScaledByHistory { .. } => {
                profile.scenario_history().get(id).map_or((1.0, 1.0), |c| {
                    (c.mastery_factor(), c.repeat_penalty(now.day()))
                })
            }
            CompletionXp::Fixed(_) => (1.0, 1.0),
        };

        let history = profile.scenario_history_mut();
        let actual_xp = match xp {
            CompletionXp::ScaledByHistory { base_xp } => {
                history.record_completion(id, record.score, record.quality, base_xp, now)
            }
            CompletionXp::Fixed(fixed) => {
                history.record_unscaled(id, record.score, record.quality, fixed, now);
                fixed
            }
        };

        XPScalingResult {
            actual_xp,
            mastery_level: history
                .get(id)
                .map_or(ScenarioMastery::Learning, ScenarioCompletion::mastery_level),
            applied_multiplier: mastery_factor * repeat_penalty,
            applied_mastery_factor: mastery_factor,
            applied_repeat_penalty: repeat_penalty,
        }
    }

    /// Records the difficulty tier and the speed and flash runs, both measured against the
    /// base per-difficulty budget (see [`speed_time_ratio`]).
    fn track_speed_and_difficulty(
        profile: &mut UserProfile,
        duration: Duration,
        difficulty: Option<Difficulty>,
    ) {
        if let Some(difficulty) = difficulty {
            profile.record_difficulty_completed(difficulty);
        }
        let time_ratio = speed_time_ratio(duration, difficulty);
        if time_ratio < SPEED_DEMON_TIME_RATIO {
            profile.record_speed_run();
        }
        if time_ratio < FLASH_TIME_RATIO {
            profile.record_flash_run();
        }
    }

    /// Build a `LevelUp` event if this completion crossed an account-level
    /// threshold, for the caller to show in its own notification queue.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::game::services::ScenarioCompletionService;
    /// use helix_trainer::game::services::CompletionEvent;
    /// use std::assert_matches;
    ///
    /// let event = ScenarioCompletionService::level_up_notification(true, 5);
    /// assert_matches!(event, Some(CompletionEvent::LevelUp { new_level: 5 }));
    ///
    /// assert!(ScenarioCompletionService::level_up_notification(false, 5).is_none());
    /// ```
    #[must_use]
    pub fn level_up_notification(leveled_up: bool, new_level: u32) -> Option<CompletionEvent> {
        leveled_up.then_some(CompletionEvent::LevelUp { new_level })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::PerformanceRating;
    use crate::testing::{cid, sid};

    fn create_test_feedback(score: u32, max_points: u32) -> Feedback {
        Feedback {
            scenario_id: sid("test"),
            outcome: crate::game::FeedbackOutcome::Optimal,
            score,
            max_points,
            rating: PerformanceRating::Perfect,
            actions_taken: 1,
            optimal_actions: 1,
            duration: Duration::from_secs(5),
            hint: None,
            user_actions: vec![],
        }
    }

    #[test]
    fn test_xp_components_base_only() {
        let feedback = create_test_feedback(100, 150);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::Repeat);

        assert_eq!(components.base_xp, 50);
        assert_eq!(components.perfect_bonus, 0);
        assert_eq!(components.first_today_bonus, 0);
        assert_eq!(components.total_base_xp, 50);
    }

    #[test]
    fn test_xp_components_perfect_bonus() {
        let feedback = create_test_feedback(100, 100);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::Repeat);

        assert_eq!(components.base_xp, 50);
        assert_eq!(components.perfect_bonus, 10);
        assert_eq!(components.total_base_xp, 60);
    }

    #[test]
    fn test_xp_components_first_today_bonus() {
        let feedback = create_test_feedback(100, 150);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::First);

        assert_eq!(components.first_today_bonus, 10);
        assert_eq!(components.total_base_xp, 60);
    }

    #[test]
    fn test_xp_components_all_bonuses() {
        let feedback = create_test_feedback(100, 100);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::First);

        assert_eq!(components.base_xp, 50);
        assert_eq!(components.perfect_bonus, 10);
        assert_eq!(components.first_today_bonus, 10);
        assert_eq!(components.total_base_xp, 70);
    }

    #[test]
    fn test_xp_components_zero_score() {
        let feedback = create_test_feedback(0, 100);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::Repeat);

        assert_eq!(components.base_xp, 0);
        assert_eq!(components.perfect_bonus, 0);
        assert_eq!(components.total_base_xp, 0);
    }

    #[test]
    fn test_xp_components_partial_score() {
        let feedback = create_test_feedback(75, 100);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::Repeat);

        assert_eq!(components.base_xp, 37);
        assert_eq!(components.perfect_bonus, 0);
        assert_eq!(components.total_base_xp, 37);
    }

    #[test]
    fn test_xp_components_high_score() {
        let feedback = create_test_feedback(200, 200);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::First);

        assert_eq!(components.base_xp, 100);
        assert_eq!(components.perfect_bonus, 20);
        assert_eq!(components.first_today_bonus, 10);
        assert_eq!(components.total_base_xp, 130);
    }

    #[test]
    fn test_xp_components_low_score() {
        let feedback = create_test_feedback(10, 100);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::Repeat);

        assert_eq!(components.base_xp, 5);
        assert_eq!(components.perfect_bonus, 0);
        assert_eq!(components.total_base_xp, 5);
    }

    #[test]
    fn test_xp_components_rounding() {
        let feedback = create_test_feedback(51, 100);
        let components =
            ScenarioCompletionService::calculate_xp_components(&feedback, FirstOfDay::Repeat);

        assert_eq!(components.base_xp, 25);
        assert_eq!(components.total_base_xp, 25);
    }

    fn record_of(commands: &[&str], tolerance: usize) -> CompletionRecord {
        let mut scenario = crate::testing::ScenarioBuilder::new()
            .id("test")
            .setup_content("line 1\n")
            .target_content("line 1\n")
            .optimal_count(1)
            .build();
        scenario.scoring.tolerance = tolerance;
        CompletionRecord::new(
            &scenario,
            &crate::testing::user_actions(commands),
            Duration::from_secs(1),
        )
    }

    #[test]
    fn test_record_commands_follow_the_actions() {
        assert_eq!(
            record_of(&["d", "w", "j"], 0).commands(),
            ["d", "w", "j"].map(cid)
        );
    }

    #[test]
    fn test_record_commands_skip_typed_text_counts_and_arguments() {
        let record = record_of(
            &["!", "Escape", " ", "3h", "f=", "T,", "r_", "/ sum", "ma("],
            0,
        );
        assert_eq!(record.commands(), ["h", "f", "T", "r", "/", "ma("].map(cid));
    }

    #[test]
    fn test_record_quality_counts_the_tolerance() {
        assert_eq!(
            record_of(&["d", "d"], 1).quality(),
            CompletionQuality::Perfect
        );
        assert_eq!(
            record_of(&["d", "d"], 0).quality(),
            CompletionQuality::Imperfect
        );
    }

    #[test]
    fn test_fixed_xp_is_not_scaled_by_history() {
        let mut profile = UserProfile::new();
        let mut tracker = PerformanceTracker::new();
        let record = record_of(&["d"], 0);
        let now = crate::testing::moment(crate::time::Timestamp::UNIX_EPOCH);

        for attempt in 1..=3 {
            let outcome = ScenarioCompletionService::record(
                &mut profile,
                &Scheduler::new(),
                &mut tracker,
                &record,
                CompletionXp::Fixed(40),
                now,
            );
            assert_eq!(outcome.scaling.actual_xp, 40);
            assert_eq!(profile.scenarios_completed(), attempt);
            assert_eq!(profile.perfect_scenarios(), attempt);
            assert_eq!(profile.commands_executed(), attempt);
        }
    }

    #[test]
    fn a_solved_scenario_rates_its_commands_as_successes() {
        let mut profile = UserProfile::new();
        let mut tracker = PerformanceTracker::new();
        let scenario = crate::testing::ScenarioBuilder::new()
            .id("s")
            .setup_content("a\n")
            .target_content("")
            .optimal_count(1)
            .build();
        let action = crate::testing::normal("d");
        let record = CompletionRecord::new(
            &scenario,
            &[UserAction::new(
                crate::helix::RecordedAction::Command(action),
                Duration::ZERO,
            )],
            Duration::from_secs(1),
        );
        let now = crate::testing::moment(crate::time::Timestamp::now());

        ScenarioCompletionService::record(
            &mut profile,
            &Scheduler::new(),
            &mut tracker,
            &record,
            CompletionXp::Fixed(1),
            now,
        );

        let card = tracker.performance(&cid("d")).expect("rated command");
        assert_eq!((card.attempts(), card.successes()), (1, 1));
    }

    #[test]
    fn the_applied_multiplier_is_mastery_times_repeat_penalty() {
        let mut profile = UserProfile::new();
        let mut tracker = PerformanceTracker::new();
        let scenario = crate::testing::ScenarioBuilder::new()
            .id("s")
            .setup_content("a\n")
            .target_content("")
            .optimal_count(1)
            .build();
        let record = CompletionRecord::new(&scenario, &[], Duration::from_secs(1));
        let now = crate::testing::moment(crate::time::Timestamp::now());
        let mut complete = || {
            ScenarioCompletionService::record(
                &mut profile,
                &Scheduler::new(),
                &mut tracker,
                &record,
                CompletionXp::ScaledByHistory { base_xp: 100 },
                now,
            )
            .scaling
        };

        // Two perfect completions make the scenario mastered
        complete();
        complete();
        let third = complete();

        assert!((third.applied_mastery_factor - 0.2).abs() < 1e-9);
        assert!((third.applied_multiplier - 0.2 * 0.7).abs() < 1e-9);
    }
}
