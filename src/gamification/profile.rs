//! User profile and XP calculation

use crate::time::Timestamp;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use super::{AchievementId, Quest};
use crate::config::Difficulty;
use crate::config::keymap::fingerprint::StoredKeymapFingerprint;
use crate::constants::{
    MAX_PLAYER_LEVEL, MINIGAME_LEVEL_BONUS_XP, MINIGAME_SCENARIO_BASE_XP,
    MINIGAME_STREAK_BONUS_DIVISOR, MINIGAME_STREAK_BONUS_MAX_XP, MINIGAME_STREAK_XP_MULTIPLIER,
    MINIGAME_XP_PER_100_POINTS, REVIEW_SUCCESS_BONUS_MAX_XP, REVIEW_XP_PER_COMMAND,
    SCENARIO_BASE_XP_PER_100_POINTS, SCENARIO_FIRST_TODAY_BONUS_XP, SCENARIO_PERFECT_BONUS_DIVISOR,
    XP_LEVEL_FORMULA_BASE, XP_LEVEL_FORMULA_EXPONENT,
};
use crate::ids::QuestId;
use crate::learning::CompletionQuality;
use crate::learning::PerformanceData;
use crate::learning::ScenarioHistory;
use crate::numeric::{self, Rounding};
use crate::sound::SoundConfig;
use crate::time::{Moment, PlayerDay};

/// An achievement id from disk that may be unknown to this build.
#[derive(Deserialize)]
#[serde(untagged)]
enum MaybeKnownAchievement {
    Known(AchievementId),
    Unknown(serde::de::IgnoredAny),
}

fn deserialize_known_achievements<'de, D>(
    deserializer: D,
) -> Result<BTreeSet<AchievementId>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Vec::<MaybeKnownAchievement>::deserialize(deserializer)?;
    let total = raw.len();
    let known: BTreeSet<AchievementId> = raw
        .into_iter()
        .filter_map(|entry| match entry {
            MaybeKnownAchievement::Known(id) => Some(id),
            MaybeKnownAchievement::Unknown(_) => None,
        })
        .collect();
    if known.len() < total {
        tracing::warn!(
            "Ignored {} unknown achievement id(s) in profile",
            total.saturating_sub(known.len())
        );
    }
    Ok(known)
}

/// Play time not yet counted into time quests, always under one minute.
///
/// Exact while the program runs; the profile stores it as whole seconds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "u64", into = "u64")]
struct PracticeRemainder(Duration);

impl PracticeRemainder {
    /// Add play time and take out the whole minutes it completes.
    fn add(&mut self, duration: Duration) -> u64 {
        let total = self.0.saturating_add(duration);
        self.0 = Duration::new(total.as_secs() % 60, total.subsec_nanos());
        total.as_secs() / 60
    }

    /// Whether there is no whole second to store.
    fn is_under_a_second(&self) -> bool {
        self.0.as_secs() == 0
    }
}

impl From<u64> for PracticeRemainder {
    fn from(stored_secs: u64) -> Self {
        Self(Duration::from_secs(stored_secs.min(59)))
    }
}

impl From<PracticeRemainder> for u64 {
    fn from(remainder: PracticeRemainder) -> Self {
        remainder.0.as_secs()
    }
}

/// User profile with progression, streaks, and achievements
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserProfile {
    /// The `level` key of profiles written before the level was derived from `total_xp`;
    /// read once on load by [`UserProfile::finish_load`], never written.
    #[serde(default, rename = "level", skip_serializing)]
    legacy_level: Option<u32>,

    /// Total XP accumulated
    pub(super) total_xp: u64,

    /// Current streak (consecutive days)
    pub(super) current_streak: u32,

    /// Longest streak ever achieved
    pub(super) longest_streak: u32,

    /// Last activity timestamp
    pub(super) last_activity: Timestamp,

    /// Unlocked achievements
    ///
    /// Ids this build does not know (e.g. written by a newer version) are
    /// dropped on load instead of failing the whole profile.
    #[serde(deserialize_with = "deserialize_known_achievements")]
    pub(super) achievements_unlocked: BTreeSet<AchievementId>,

    /// Active daily quests
    pub(super) daily_quests: Vec<Quest>,

    /// Last time quests were refreshed
    pub(super) last_quest_refresh: Timestamp,

    /// The completed-quest set of profiles written before completion lived on the
    /// quests; read once on load by [`UserProfile::finish_load`], never written.
    #[serde(default, rename = "completed_quests_today", skip_serializing)]
    legacy_rewarded_quests: HashSet<QuestId>,

    /// The latest player day that earned the training first-of-day bonus
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_training_bonus_day: Option<PlayerDay>,

    /// Last player day counted into the streak or covered by a freeze; the streak gap is
    /// measured from it, and it only moves forward
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) last_streak_day: Option<PlayerDay>,

    /// Streak freeze available (protects from one missed day)
    pub(super) streak_freeze_available: bool,

    /// Play time the time quests have not counted yet
    #[serde(
        default,
        rename = "practice_remainder_secs",
        skip_serializing_if = "PracticeRemainder::is_under_a_second"
    )]
    practice_remainder: PracticeRemainder,

    /// Total scenarios completed
    pub(super) scenarios_completed: u32,

    /// Perfect scenario count
    pub(super) perfect_scenarios: u32,

    /// Total commands executed
    pub(super) commands_executed: u32,

    /// Scenario completion history and mastery tracking
    #[serde(default)]
    pub(super) scenario_history: ScenarioHistory,

    /// Best score achieved in mini-game mode
    #[serde(default)]
    pub(super) minigame_high_score: u64,

    /// Best streak achieved in mini-game mode
    #[serde(default)]
    pub(super) minigame_best_streak: u32,

    /// Total number of mini-game sessions played
    #[serde(default)]
    pub(super) minigame_games_played: u32,

    /// Sound configuration for audio feedback
    #[serde(default)]
    pub(super) sound_config: SoundConfig,

    /// Challenge mode progress (daily puzzle tracking)
    #[serde(default)]
    pub(super) challenge_progress: crate::gamification::ChallengeProgress,

    /// Survival mode best level reached
    #[serde(default)]
    pub(super) survival_best_level: u32,

    /// Survival mode best scenarios completed in single run
    #[serde(default)]
    pub(super) survival_best_scenarios: u32,

    /// Persisted FSRS/PerformanceTracker data
    #[serde(default)]
    pub(super) performance_data: PerformanceData,

    /// Count of scenario completions finished in under
    /// `SPEED_DEMON_TIME_RATIO` of a
    /// scenario's time budget, in either Training or arcade mode. Powers
    /// `SpeedDemon`/`Speedrunner`.
    #[serde(default)]
    pub(super) speed_run_count: u32,

    /// Count of scenario completions finished in under
    /// `FLASH_TIME_RATIO` of a scenario's
    /// time budget, in either Training or arcade mode. Powers `Flash`.
    #[serde(default)]
    pub(super) flash_run_count: u32,

    /// Difficulty levels completed at least once, across any mode. Powers `Polyglot`.
    #[serde(default)]
    pub(super) difficulties_completed: BTreeSet<Difficulty>,

    /// Fingerprint of the resolved keymap bindings active when review
    /// history was last recorded, or `None` if no custom keymap has ever
    /// been active for this profile. A pre-tag bare number loads as
    /// [`StoredKeymapFingerprint::Legacy`].
    ///
    /// Compared at startup against the currently resolved keymap: a
    /// mismatch means FSRS review history was built under a different key
    /// mapping than the one now active, which callers surface as a
    /// notification rather than silently trusting stale scheduling data.
    #[serde(
        default,
        deserialize_with = "crate::config::keymap::fingerprint::lenient_stored_fingerprint"
    )]
    pub(super) keymap_fingerprint: Option<StoredKeymapFingerprint>,
}

impl UserProfile {
    /// Create a new user profile
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::UserProfile;
    ///
    /// let profile = UserProfile::new();
    /// assert_eq!(profile.level(), 1);
    /// assert_eq!(profile.total_xp(), 0);
    /// assert_eq!(profile.current_streak(), 0);
    /// ```
    pub fn new() -> Self {
        Self::new_at(Timestamp::now())
    }

    /// Create a new user profile with an explicit creation timestamp
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::time::Timestamp;
    /// use helix_trainer::gamification::UserProfile;
    ///
    /// let profile = UserProfile::new_at(Timestamp::now());
    /// assert_eq!(profile.level(), 1);
    /// ```
    pub fn new_at(now: Timestamp) -> Self {
        Self {
            legacy_level: None,
            total_xp: 0,
            current_streak: 0,
            longest_streak: 0,
            last_activity: now,
            achievements_unlocked: BTreeSet::new(),
            daily_quests: Vec::new(),
            last_quest_refresh: now,
            legacy_rewarded_quests: HashSet::new(),
            last_training_bonus_day: None,
            last_streak_day: None,
            streak_freeze_available: false,
            practice_remainder: PracticeRemainder::default(),
            scenarios_completed: 0,
            perfect_scenarios: 0,
            commands_executed: 0,
            scenario_history: ScenarioHistory::new(),
            minigame_high_score: 0,
            minigame_best_streak: 0,
            minigame_games_played: 0,
            sound_config: SoundConfig::default(),
            challenge_progress: crate::gamification::ChallengeProgress::default(),
            survival_best_level: 0,
            survival_best_scenarios: 0,
            performance_data: PerformanceData::default(),
            speed_run_count: 0,
            flash_run_count: 0,
            difficulties_completed: BTreeSet::new(),
            keymap_fingerprint: None,
        }
    }

    /// Add XP and update level if needed
    ///
    /// Returns true if leveled up
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::UserProfile;
    ///
    /// let mut profile = UserProfile::new();
    /// let leveled_up = profile.add_xp(100);
    /// assert!(leveled_up); // Leveled up from 1 to 2
    /// assert_eq!(profile.level(), 2);
    /// ```
    pub fn add_xp(&mut self, xp: u64) -> bool {
        let old_level = self.level();
        self.total_xp = self.total_xp.saturating_add(xp);
        self.level() > old_level
    }

    /// Total XP accumulated.
    #[must_use]
    pub fn total_xp(&self) -> u64 {
        self.total_xp
    }

    /// Current streak in consecutive days.
    #[must_use]
    pub fn current_streak(&self) -> u32 {
        self.current_streak
    }

    /// Longest streak ever achieved; never below the current streak.
    #[must_use]
    pub fn longest_streak(&self) -> u32 {
        self.longest_streak
    }

    /// When the player was last active.
    #[must_use]
    pub fn last_activity(&self) -> Timestamp {
        self.last_activity
    }

    /// Unlocked achievements.
    #[must_use]
    pub fn achievements_unlocked(&self) -> &BTreeSet<AchievementId> {
        &self.achievements_unlocked
    }

    /// Today's quests.
    #[must_use]
    pub fn daily_quests(&self) -> &[Quest] {
        &self.daily_quests
    }

    /// Today's quests, for progress updates.
    pub fn daily_quests_mut(&mut self) -> &mut [Quest] {
        &mut self.daily_quests
    }

    /// Replace today's quests.
    pub fn set_daily_quests(&mut self, quests: Vec<Quest>) {
        self.daily_quests = quests;
    }

    /// When the daily quests were last refreshed.
    #[must_use]
    pub fn last_quest_refresh(&self) -> Timestamp {
        self.last_quest_refresh
    }

    /// Whether a streak freeze is held.
    #[must_use]
    pub fn streak_freeze_available(&self) -> bool {
        self.streak_freeze_available
    }

    /// Scenarios completed; never below the perfect count.
    #[must_use]
    pub fn scenarios_completed(&self) -> u32 {
        self.scenarios_completed
    }

    /// Scenarios completed perfectly.
    #[must_use]
    pub fn perfect_scenarios(&self) -> u32 {
        self.perfect_scenarios
    }

    /// Commands executed in total.
    #[must_use]
    pub fn commands_executed(&self) -> u32 {
        self.commands_executed
    }

    /// Scenario completion history.
    #[must_use]
    pub fn scenario_history(&self) -> &ScenarioHistory {
        &self.scenario_history
    }

    /// Scenario completion history, for recording completions.
    pub fn scenario_history_mut(&mut self) -> &mut ScenarioHistory {
        &mut self.scenario_history
    }

    /// Best score in arcade mode.
    #[must_use]
    pub fn minigame_high_score(&self) -> u64 {
        self.minigame_high_score
    }

    /// Best streak in arcade mode.
    #[must_use]
    pub fn minigame_best_streak(&self) -> u32 {
        self.minigame_best_streak
    }

    /// Arcade sessions played.
    #[must_use]
    pub fn minigame_games_played(&self) -> u32 {
        self.minigame_games_played
    }

    /// Sound settings.
    #[must_use]
    pub fn sound_config(&self) -> &SoundConfig {
        &self.sound_config
    }

    /// Replace the sound settings.
    pub fn set_sound_config(&mut self, config: SoundConfig) {
        self.sound_config = config;
    }

    /// The sound settings, for changing one of them.
    pub fn sound_config_mut(&mut self) -> &mut SoundConfig {
        &mut self.sound_config
    }

    /// Daily challenge progress.
    #[must_use]
    pub fn challenge_progress(&self) -> &crate::gamification::ChallengeProgress {
        &self.challenge_progress
    }

    /// Daily challenge progress, for recording attempts.
    pub fn challenge_progress_mut(&mut self) -> &mut crate::gamification::ChallengeProgress {
        &mut self.challenge_progress
    }

    /// Best level reached in survival mode.
    #[must_use]
    pub fn survival_best_level(&self) -> u32 {
        self.survival_best_level
    }

    /// Most scenarios completed in one survival run.
    #[must_use]
    pub fn survival_best_scenarios(&self) -> u32 {
        self.survival_best_scenarios
    }

    /// Per-command FSRS data.
    #[must_use]
    pub fn performance_data(&self) -> &PerformanceData {
        &self.performance_data
    }

    /// Replace the per-command FSRS data.
    pub fn set_performance_data(&mut self, data: PerformanceData) {
        self.performance_data = data;
    }

    /// Completions under the speed-run time budget.
    #[must_use]
    pub fn speed_run_count(&self) -> u32 {
        self.speed_run_count
    }

    /// Completions under the flash-run time budget.
    #[must_use]
    pub fn flash_run_count(&self) -> u32 {
        self.flash_run_count
    }

    /// Difficulty levels completed at least once.
    #[must_use]
    pub fn difficulties_completed(&self) -> &BTreeSet<Difficulty> {
        &self.difficulties_completed
    }

    /// Fingerprint of the keymap active when review history was last recorded.
    #[must_use]
    pub fn keymap_fingerprint(&self) -> Option<StoredKeymapFingerprint> {
        self.keymap_fingerprint
    }

    /// Record the fingerprint of the keymap now active.
    pub fn set_keymap_fingerprint(&mut self, fingerprint: Option<StoredKeymapFingerprint>) {
        self.keymap_fingerprint = fingerprint;
    }

    /// Count a completed scenario, perfect or not; the completed count never falls below
    /// the perfect count.
    pub fn record_scenario_completed(&mut self, quality: CompletionQuality) {
        self.scenarios_completed = self.scenarios_completed.saturating_add(1);
        if quality == CompletionQuality::Perfect {
            self.perfect_scenarios = self.perfect_scenarios.saturating_add(1);
        }
    }

    /// Count commands executed in a finished scenario.
    pub fn add_commands_executed(&mut self, count: u32) {
        self.commands_executed = self.commands_executed.saturating_add(count);
    }

    /// Count a completion under the speed-run time budget.
    pub fn record_speed_run(&mut self) {
        self.speed_run_count = self.speed_run_count.saturating_add(1);
    }

    /// Count a completion under the flash-run time budget.
    pub fn record_flash_run(&mut self) {
        self.flash_run_count = self.flash_run_count.saturating_add(1);
    }

    /// Add play time for the time quests and return the whole minutes now to be counted.
    ///
    /// The part below one minute stays in the profile, so short scenarios add up across
    /// restarts.
    pub(crate) fn take_practice_minutes(&mut self, duration: Duration) -> u64 {
        self.practice_remainder.add(duration)
    }

    /// Remember that a difficulty level was completed.
    pub fn record_difficulty_completed(&mut self, difficulty: Difficulty) {
        self.difficulties_completed.insert(difficulty);
    }

    /// Record a finished arcade game: bump the games played and keep the best score and
    /// streak. Returns whether `score` beat the previous high score.
    pub fn record_minigame_result(&mut self, score: u64, best_streak: u32) -> bool {
        let new_high_score = score > self.minigame_high_score;
        if new_high_score {
            self.minigame_high_score = score;
        }
        self.minigame_best_streak = self.minigame_best_streak.max(best_streak);
        self.minigame_games_played = self.minigame_games_played.saturating_add(1);
        new_high_score
    }

    /// The level implied by `total_xp`, the single source of truth.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::UserProfile;
    ///
    /// let mut profile = UserProfile::new();
    /// assert_eq!(profile.level(), 1);
    /// profile.add_xp(150);
    /// assert_eq!(profile.level(), 2);
    /// ```
    #[must_use]
    pub fn level(&self) -> u32 {
        XPCalculator::level_from_xp(self.total_xp)
    }

    /// Position of this profile inside its current level.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::UserProfile;
    ///
    /// let mut profile = UserProfile::new();
    /// profile.add_xp(150);
    /// let progress = profile.level_progress();
    /// assert_eq!((progress.earned(), progress.span()), (50, 183));
    /// ```
    #[must_use]
    pub fn level_progress(&self) -> LevelProgress {
        LevelProgress::at(self.level(), self.total_xp)
    }

    /// XP earned inside the current level, clamped to `[0, level span]`.
    ///
    /// Safe for any `(level, total_xp)` pair, including ones that are
    /// inconsistent with each other.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::UserProfile;
    ///
    /// let mut profile = UserProfile::new();
    /// profile.add_xp(150);
    /// assert_eq!(profile.xp_in_level(), 50);
    /// ```
    pub fn xp_in_level(&self) -> u64 {
        self.level_progress().earned()
    }

    /// Get XP progress to next level (0.0 - 1.0)
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::UserProfile;
    ///
    /// let mut profile = UserProfile::new();
    /// profile.add_xp(50); // 50/100 XP to level 2
    /// assert_eq!(profile.xp_progress(), 0.5);
    /// ```
    pub fn xp_progress(&self) -> f64 {
        self.level_progress().ratio()
    }

    /// The quests completed today, derived from the quests themselves.
    pub fn completed_quests_today(&self) -> impl Iterator<Item = &Quest> {
        self.daily_quests
            .iter()
            .filter(|quest| quest.status().is_completed())
    }

    /// Check if quest is completed today
    pub fn is_quest_completed(&self, quest_id: &QuestId) -> bool {
        self.completed_quests_today()
            .any(|quest| quest.id == *quest_id)
    }

    /// Record that today's quest `quest_id` was completed and rewarded.
    ///
    /// Returns `false`, changing nothing, when no daily quest has that id.
    pub fn complete_quest(&mut self, quest_id: &QuestId) -> bool {
        let Some(quest) = self
            .daily_quests
            .iter_mut()
            .find(|quest| quest.id == *quest_id)
        else {
            return false;
        };
        quest.mark_rewarded();
        true
    }

    /// Bring a freshly deserialized profile to its invariants, logging each repair: the
    /// streak and completion bounds hold, the stored level is ignored in favor of the one
    /// derived from the total XP, and the legacy completed-quest set marks the quests whose
    /// completion XP was already granted (no XP is granted retroactively).
    pub(crate) fn finish_load(&mut self) {
        if let Some(stored) = self.legacy_level.take()
            && stored != self.level()
        {
            tracing::warn!(
                stored,
                derived = self.level(),
                "Stored level disagrees with total_xp; the derived level is used"
            );
        }
        if self.longest_streak < self.current_streak {
            tracing::warn!(
                longest = self.longest_streak,
                current = self.current_streak,
                "Longest streak below the current streak; repaired"
            );
            self.longest_streak = self.current_streak;
        }
        if self.scenarios_completed < self.perfect_scenarios {
            tracing::warn!(
                completed = self.scenarios_completed,
                perfect = self.perfect_scenarios,
                "Completed scenarios below the perfect count; repaired"
            );
            self.scenarios_completed = self.perfect_scenarios;
        }
        for quest in &mut self.daily_quests {
            if quest.status().is_completed() && self.legacy_rewarded_quests.contains(&quest.id) {
                quest.mark_rewarded();
            }
        }
        self.legacy_rewarded_quests.clear();
    }

    /// Check if achievement is unlocked
    pub fn has_achievement(&self, achievement: &AchievementId) -> bool {
        self.achievements_unlocked.contains(achievement)
    }

    /// Unlock achievement
    ///
    /// Returns true if newly unlocked (was not already unlocked)
    pub fn unlock_achievement(&mut self, achievement: AchievementId) -> bool {
        self.achievements_unlocked.insert(achievement)
    }

    /// Whether a training completion on `today` earns the first-of-day bonus.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{FirstOfDay, UserProfile};
    /// use helix_trainer::time::PlayerDay;
    ///
    /// let today = PlayerDay::from_ymd(2026, 1, 15).unwrap();
    /// let mut profile = UserProfile::new();
    /// assert_eq!(profile.training_bonus(today), FirstOfDay::First);
    ///
    /// profile.claim_training_bonus(today);
    /// assert_eq!(profile.training_bonus(today), FirstOfDay::Repeat);
    /// ```
    #[must_use]
    pub fn training_bonus(&self, today: PlayerDay) -> FirstOfDay {
        if self.last_training_bonus_day.is_none_or(|day| day < today) {
            FirstOfDay::First
        } else {
            FirstOfDay::Repeat
        }
    }

    /// Mark `today`'s first-of-day bonus as granted; the stored day never moves backward.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{FirstOfDay, UserProfile};
    /// # let now = helix_trainer::time::Moment::new(helix_trainer::time::Timestamp::UNIX_EPOCH, helix_trainer::time::Zone::UTC);
    ///
    /// let mut profile = UserProfile::new();
    /// profile.claim_training_bonus(now.day());
    /// assert_eq!(profile.training_bonus(now.day()), FirstOfDay::Repeat);
    /// ```
    pub fn claim_training_bonus(&mut self, today: PlayerDay) {
        self.last_training_bonus_day = self.last_training_bonus_day.max(Some(today));
    }

    /// Clamps stored days implausibly far ahead of `now` back to today (FR-003 load clamp).
    ///
    /// A clock that ran far ahead and was then corrected would otherwise freeze quest
    /// refresh, streak and challenge until real time caught up. Days within
    /// [`crate::time::PlayerDay::MAX_AHEAD_DAYS`] stay forward-only.
    pub fn clamp_future_days(&mut self, now: &Moment) {
        let today = now.day();
        let implausible = |instant: Timestamp| {
            let day = now.day_of(instant);
            day.clamp_ahead(today) != day
        };
        if implausible(self.last_quest_refresh) {
            self.last_quest_refresh = now.instant();
        }
        if implausible(self.last_activity) {
            self.last_activity = now.instant();
        }
        self.last_training_bonus_day = self
            .last_training_bonus_day
            .map(|day| day.clamp_ahead(today));
        self.last_streak_day = self.last_streak_day.map(|day| day.clamp_ahead(today));
        self.challenge_progress.clamp_future_day(today);
        self.scenario_history.clamp_future_days(today);
    }

    /// Reset daily quest state (called at midnight)
    ///
    /// The refresh instant only moves forward: a stored instant later than `now`
    /// is kept, so a clock that ran ahead never rewinds the stored day.
    pub fn reset_daily_quests(&mut self, now: Timestamp) {
        self.daily_quests.clear();
        self.last_quest_refresh = self.last_quest_refresh.max(now);
    }
}

/// Direct writes of the stored values, for tests that need a specific state.
#[cfg(any(test, feature = "test-util"))]
#[cfg_attr(docsrs, doc(cfg(feature = "test-util")))]
impl UserProfile {
    /// Add a quest to today's quests.
    pub fn push_daily_quest(&mut self, quest: Quest) {
        self.daily_quests.push(quest);
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_total_xp(&mut self, value: u64) {
        self.total_xp = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_current_streak(&mut self, value: u32) {
        self.current_streak = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_longest_streak(&mut self, value: u32) {
        self.longest_streak = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_last_activity(&mut self, value: Timestamp) {
        self.last_activity = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_last_quest_refresh(&mut self, value: Timestamp) {
        self.last_quest_refresh = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_streak_freeze_available(&mut self, value: bool) {
        self.streak_freeze_available = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_scenarios_completed(&mut self, value: u32) {
        self.scenarios_completed = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_perfect_scenarios(&mut self, value: u32) {
        self.perfect_scenarios = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_commands_executed(&mut self, value: u32) {
        self.commands_executed = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_minigame_high_score(&mut self, value: u64) {
        self.minigame_high_score = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_minigame_best_streak(&mut self, value: u32) {
        self.minigame_best_streak = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_minigame_games_played(&mut self, value: u32) {
        self.minigame_games_played = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_survival_best_level(&mut self, value: u32) {
        self.survival_best_level = value;
    }

    /// Set the stored value, bypassing the invariants the recording methods keep.
    pub fn set_survival_best_scenarios(&mut self, value: u32) {
        self.survival_best_scenarios = value;
    }
}

impl Default for UserProfile {
    fn default() -> Self {
        Self::new()
    }
}

/// XP earned inside a level together with the XP the level spans.
///
/// Every screen that shows level progress (label, percentage, gauge) derives it from this one
/// value so they cannot disagree. `earned` never exceeds `span`.
///
/// # Examples
///
/// ```
/// use helix_trainer::gamification::LevelProgress;
///
/// let progress = LevelProgress::at(22, 9822);
/// assert_eq!((progress.earned(), progress.span()), (199, 696));
/// assert_eq!(progress.percent(), 28);
///
/// let empty = LevelProgress::new(5, 0);
/// assert_eq!((empty.earned(), empty.span(), empty.ratio()), (0, 0, 1.0));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelProgress {
    earned: u64,
    span: u64,
}

impl LevelProgress {
    /// Builds a progress value, clamping `earned` to `span`.
    #[must_use]
    pub fn new(earned: u64, span: u64) -> Self {
        Self {
            earned: earned.min(span),
            span,
        }
    }

    /// Progress of `total_xp` inside `level`.
    ///
    /// The next level is `level + 1`, saturating so a profile at the level cap does not
    /// overflow (#523); a `total_xp` outside the level's range is clamped to `0` or the span.
    #[must_use]
    pub fn at(level: u32, total_xp: u64) -> Self {
        let start = XPCalculator::xp_for_level(level);
        let end = XPCalculator::xp_for_level(level.saturating_add(1));
        Self::new(total_xp.saturating_sub(start), end.saturating_sub(start))
    }

    /// XP earned inside the level.
    #[must_use]
    pub fn earned(self) -> u64 {
        self.earned
    }

    /// XP the level spans.
    #[must_use]
    pub fn span(self) -> u64 {
        self.span
    }

    /// Fraction of the level completed in `0.0..=1.0`; a zero-XP span counts as complete.
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "integer counters and scores stay far below 2^52, so the f64 value is exact"
    )]
    pub fn ratio(self) -> f64 {
        if self.span == 0 {
            1.0
        } else {
            self.earned as f64 / self.span as f64
        }
    }

    /// Whole percentage of the level completed, rounded down, in `0..=100`.
    #[must_use]
    pub fn percent(self) -> u32 {
        crate::numeric::floor_percent(self.ratio())
    }
}

/// Whether a training completion is the first one of its player day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FirstOfDay {
    /// Earns the first-of-day bonus.
    First,
    /// The day's bonus is already granted.
    Repeat,
}

/// Components of a training-scenario XP award before mastery scaling
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XPComponents {
    /// XP derived from the scenario score
    pub base_xp: u64,
    /// Bonus for a perfect score
    pub perfect_bonus: u64,
    /// Bonus for the first completion of the day
    pub first_today_bonus: u64,
    /// Sum of the three components
    pub total_base_xp: u64,
}

/// XP calculation and leveling formulas
pub struct XPCalculator;

impl XPCalculator {
    /// Total XP required to reach a given level (minimum XP threshold)
    ///
    /// Formula: `100 * (level-1)^1.5` for level >= 2, 0 for level 1
    ///
    /// This gives XP thresholds:
    /// - Level 1: 0 XP
    /// - Level 2: 100 XP
    /// - Level 3: 283 XP
    /// - Level 5: 900 XP
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::XPCalculator;
    ///
    /// assert_eq!(XPCalculator::xp_for_level(1), 0);      // Level 1 starts at 0
    /// assert_eq!(XPCalculator::xp_for_level(2), 100);    // Level 2 starts at 100
    /// assert_eq!(XPCalculator::xp_for_level(3), 283);    // Level 3 starts at 283 (rounded)
    /// ```
    pub fn xp_for_level(level: u32) -> u64 {
        if level <= 1 {
            0
        } else {
            numeric::to_u64(
                XP_LEVEL_FORMULA_BASE
                    * (f64::from(level.saturating_sub(1))).powf(XP_LEVEL_FORMULA_EXPONENT),
                Rounding::Nearest,
            )
        }
    }

    /// Calculate level from total XP
    ///
    /// Uses binary search to find the highest level where threshold <= `total_xp`
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::XPCalculator;
    ///
    /// assert_eq!(XPCalculator::level_from_xp(0), 1);
    /// assert_eq!(XPCalculator::level_from_xp(99), 1);
    /// assert_eq!(XPCalculator::level_from_xp(100), 2);
    /// assert_eq!(XPCalculator::level_from_xp(283), 3);
    /// ```
    pub fn level_from_xp(total_xp: u64) -> u32 {
        // Binary search for level
        let mut low = 1u32;
        let mut high = MAX_PLAYER_LEVEL;

        while low < high {
            let mid = low.saturating_add(high).div_ceil(2);
            if Self::xp_for_level(mid) <= total_xp {
                low = mid;
            } else {
                high = mid.saturating_sub(1);
            }
        }

        low.max(1)
    }

    /// Calculate XP reward for quest completion
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{Progress, QuestDifficulty, QuestType, XPCalculator};
    /// use helix_trainer::ids::NormalizedCommand;
    /// use std::num::NonZeroU32;
    ///
    /// let target = |count| Progress::new(NonZeroU32::new(count).unwrap());
    ///
    /// let easy_practice = QuestType::CommandPractice {
    ///     command: NormalizedCommand::from_raw("w").unwrap(),
    ///     progress: target(5),
    /// };
    /// assert_eq!(XPCalculator::quest_xp_reward(&easy_practice, QuestDifficulty::Easy), 25);
    ///
    /// let hard_scenario = QuestType::ScenarioCompletion {
    ///     progress: target(3),
    /// };
    /// assert_eq!(XPCalculator::quest_xp_reward(&hard_scenario, QuestDifficulty::Hard), 150);
    /// ```
    #[expect(
        clippy::match_same_arms,
        reason = "arms stay apart to document each case"
    )]
    pub fn quest_xp_reward(
        quest_type: &super::QuestType,
        difficulty: super::QuestDifficulty,
    ) -> u32 {
        use super::{QuestDifficulty, QuestType};

        match quest_type {
            QuestType::CommandPractice { .. } => match difficulty {
                QuestDifficulty::Easy => 25,
                QuestDifficulty::Medium => 50,
                QuestDifficulty::Hard => 100,
            },
            QuestType::ScenarioCompletion { .. } => match difficulty {
                QuestDifficulty::Easy => 30,
                QuestDifficulty::Medium => 75,
                QuestDifficulty::Hard => 150,
            },
            QuestType::SpeedRun { .. } => match difficulty {
                QuestDifficulty::Easy => 50,
                QuestDifficulty::Medium => 100,
                QuestDifficulty::Hard => 200,
            },
            QuestType::TimeInvested { .. } => match difficulty {
                QuestDifficulty::Easy => 25,
                QuestDifficulty::Medium => 50,
                QuestDifficulty::Hard => 25, // No hard variant
            },
            QuestType::Exploration { .. } => match difficulty {
                QuestDifficulty::Easy => 40,
                QuestDifficulty::Medium => 80,
                QuestDifficulty::Hard => 160,
            },
        }
    }

    /// XP components for a completed training scenario, before mastery scaling
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::{FirstOfDay, XPCalculator};
    /// use helix_trainer::learning::CompletionQuality;
    ///
    /// let xp = XPCalculator::training_xp_components(
    ///     100,
    ///     CompletionQuality::Perfect,
    ///     FirstOfDay::First,
    /// );
    /// assert_eq!(xp.total_base_xp, 50 + 10 + 10);
    /// ```
    #[must_use]
    pub fn training_xp_components(
        score: u32,
        quality: CompletionQuality,
        first_of_day: FirstOfDay,
    ) -> XPComponents {
        let base_xp = (u64::from(score) * SCENARIO_BASE_XP_PER_100_POINTS) / 100;
        let perfect_bonus = if quality == CompletionQuality::Perfect {
            base_xp / SCENARIO_PERFECT_BONUS_DIVISOR
        } else {
            0
        };
        let first_today_bonus = if first_of_day == FirstOfDay::First {
            SCENARIO_FIRST_TODAY_BONUS_XP
        } else {
            0
        };
        let total_base_xp = base_xp
            .saturating_add(perfect_bonus)
            .saturating_add(first_today_bonus);

        XPComponents {
            base_xp,
            perfect_bonus,
            first_today_bonus,
            total_base_xp,
        }
    }

    /// XP for one arcade scenario completion at the given streak
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::XPCalculator;
    ///
    /// assert_eq!(XPCalculator::arcade_scenario_xp(1), 15);
    /// assert_eq!(XPCalculator::arcade_scenario_xp(5), 23);
    /// ```
    #[must_use]
    pub fn arcade_scenario_xp(streak: u32) -> u64 {
        MINIGAME_SCENARIO_BASE_XP.saturating_add(
            u64::from(streak.saturating_sub(1)).saturating_mul(MINIGAME_STREAK_XP_MULTIPLIER),
        )
    }

    /// XP for a finished review session: a flat amount per completed command plus a
    /// bonus proportional to the share of commands recalled successfully
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::XPCalculator;
    ///
    /// assert_eq!(XPCalculator::review_session_xp(5, 3), 62);
    /// assert_eq!(XPCalculator::review_session_xp(0, 0), 0);
    /// ```
    #[must_use]
    #[expect(
        clippy::cast_precision_loss,
        reason = "integer counters and scores stay far below 2^52, so the f64 value is exact"
    )]
    pub fn review_session_xp(completed: usize, recalled: usize) -> u64 {
        let success_rate = if completed > 0 {
            recalled as f64 / completed as f64
        } else {
            0.0
        };
        (completed as u64)
            .saturating_mul(REVIEW_XP_PER_COMMAND)
            .saturating_add(numeric::to_u64(
                success_rate * REVIEW_SUCCESS_BONUS_MAX_XP,
                Rounding::Floor,
            ))
    }

    /// Calculate XP earned from mini-game session
    ///
    /// # Arguments
    ///
    /// * `score` - Total score achieved
    /// * `level` - Final difficulty level reached
    /// * `best_streak` - Best streak achieved
    ///
    /// # Formula
    ///
    /// - Base XP: 1 XP per 100 points scored
    /// - Level bonus: 10 XP per difficulty level reached
    /// - Streak bonus: 15 XP per 5 streak achieved
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::gamification::XPCalculator;
    ///
    /// // Score 5000, level 3, streak 10
    /// let xp = XPCalculator::minigame_xp(5000, 3, 10);
    /// assert_eq!(xp, 50 + 30 + 30); // 50 (score) + 30 (level) + 30 (streak) = 110
    ///
    /// // Score 10000, level 5, streak 25
    /// let xp = XPCalculator::minigame_xp(10000, 5, 25);
    /// assert_eq!(xp, 100 + 50 + 75); // 100 + 50 + 75 = 225
    /// ```
    pub fn minigame_xp(score: u64, level: u32, best_streak: u32) -> u64 {
        // Base XP per 100 points scored
        let base_xp = score / MINIGAME_XP_PER_100_POINTS;

        // Level bonus per level reached
        let level_bonus = u64::from(level).saturating_mul(MINIGAME_LEVEL_BONUS_XP);

        // Streak bonus per streak milestone
        let streak_bonus = (u64::from(best_streak) / MINIGAME_STREAK_BONUS_DIVISOR)
            .saturating_mul(MINIGAME_STREAK_BONUS_MAX_XP);

        base_xp
            .saturating_add(level_bonus)
            .saturating_add(streak_bonus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::qid;

    #[test]
    fn practice_time_counts_whole_minutes_and_keeps_the_rest() {
        let mut profile = UserProfile::new();
        let short = Duration::from_millis(20_500);

        assert_eq!(profile.take_practice_minutes(short), 0);
        assert_eq!(profile.take_practice_minutes(short), 0);
        assert_eq!(profile.take_practice_minutes(short), 1);
        assert_eq!(profile.practice_remainder.0, Duration::from_millis(1_500));
        assert_eq!(
            serde_json::to_value(&profile).unwrap()["practice_remainder_secs"],
            1
        );
    }

    #[test]
    fn a_stored_practice_remainder_stays_below_a_minute() {
        let mut stored = serde_json::to_value(UserProfile::new()).unwrap();
        stored["practice_remainder_secs"] = 600.into();

        let mut profile: UserProfile = serde_json::from_value(stored.clone()).unwrap();

        assert_eq!(profile.take_practice_minutes(Duration::from_secs(1)), 1);
        assert_eq!(profile.take_practice_minutes(Duration::ZERO), 0);

        stored
            .as_object_mut()
            .unwrap()
            .remove("practice_remainder_secs");
        let older: UserProfile = serde_json::from_value(stored).unwrap();
        assert_eq!(older.practice_remainder, PracticeRemainder::default());
        let written = serde_json::to_value(&older).unwrap();
        assert!(written.get("practice_remainder_secs").is_none());
    }

    fn profile_with_every_day_ahead_by(days: i64, clock: &crate::time::FakeClock) -> UserProfile {
        use crate::gamification::ChallengeDay;
        use crate::time::Clock;

        let ahead = clock.now().plus_days(days);
        let mut profile = UserProfile::new_at(clock.now());
        profile.set_last_quest_refresh(ahead);
        profile.set_last_activity(ahead);
        profile
            .challenge_progress_mut()
            .set_last_challenge_date(ChallengeDay::On(clock.day_of(ahead)));
        profile.last_training_bonus_day = Some(clock.day_of(ahead));
        profile.last_streak_day = Some(clock.day_of(ahead));
        profile
    }

    /// FR-003: today + 2 stays forward-only, today + 3 is clamped to today.
    #[test]
    fn test_clamp_future_days_boundary() {
        use crate::gamification::ChallengeDay;
        use crate::time::Clock;

        let clock = crate::time::FakeClock::at("2026-01-15T12:00:00Z");
        let today = clock.player_day();

        let mut kept = profile_with_every_day_ahead_by(2, &clock);
        let before = (kept.last_quest_refresh(), kept.last_activity());
        kept.clamp_future_days(&clock.moment());
        let ahead = clock.day_of(clock.now().plus_days(2));
        assert_eq!(kept.last_training_bonus_day, Some(ahead));
        assert_eq!(kept.last_streak_day, Some(ahead));
        assert_eq!((kept.last_quest_refresh(), kept.last_activity()), before);
        assert_ne!(
            kept.challenge_progress().last_challenge_date(),
            ChallengeDay::On(today)
        );

        let mut clamped = profile_with_every_day_ahead_by(3, &clock);
        clamped.clamp_future_days(&clock.moment());
        assert_eq!(clamped.last_training_bonus_day, Some(today));
        assert_eq!(clamped.last_streak_day, Some(today));
        assert_eq!(clamped.last_quest_refresh(), clock.now());
        assert_eq!(clamped.last_activity(), clock.now());
        assert_eq!(
            clamped.challenge_progress().last_challenge_date(),
            ChallengeDay::On(today)
        );
    }

    #[test]
    fn the_training_bonus_claim_only_moves_forward() {
        use crate::time::Clock;

        let clock = crate::time::FakeClock::at("2026-01-15T12:00:00Z");
        let yesterday = clock.player_day();
        clock.advance_days(1);
        let today = clock.player_day();
        let mut profile = UserProfile::new_at(clock.now());

        profile.claim_training_bonus(today);
        profile.claim_training_bonus(yesterday);

        assert_eq!(profile.training_bonus(today), FirstOfDay::Repeat);
    }

    /// FR-003: a clock that ran far ahead and was then corrected does not freeze the day rules.
    #[test]
    fn test_clock_ran_ahead_then_corrected() {
        use crate::time::Clock;

        let clock = crate::time::FakeClock::at("2026-01-15T12:00:00Z");
        let mut profile = profile_with_every_day_ahead_by(30, &clock);

        profile.clamp_future_days(&clock.moment());
        clock.advance_days(1);
        let tomorrow = clock.moment();

        assert!(tomorrow.day() > tomorrow.day_of(profile.last_quest_refresh()));
        assert!(tomorrow.day() > tomorrow.day_of(profile.last_activity()));
        assert!(profile.challenge_progress().can_attempt(tomorrow.day()));
    }

    #[test]
    fn profile_with_unknown_keymap_fingerprint_tag_loads_without_fingerprint() {
        let mut json = serde_json::to_value(UserProfile::new()).unwrap();
        json["keymap_fingerprint"] = serde_json::json!({"Sha256V2": "abc"});
        let profile: UserProfile = serde_json::from_str(&json.to_string()).unwrap();
        assert_eq!(profile.keymap_fingerprint, None);

        json["keymap_fingerprint"] = serde_json::json!("garbage");
        assert!(serde_json::from_str::<UserProfile>(&json.to_string()).is_err());
    }

    /// Golden values derived from the pre-#485 inline formulas; they pin current
    /// behavior so the move into `XPCalculator` cannot change any award.
    #[test]
    fn golden_training_xp_components() {
        let cases: [(u32, bool, bool, [u64; 4]); 6] = [
            (100, true, false, [50, 10, 0, 60]),
            (100, true, true, [50, 10, 10, 70]),
            (85, false, false, [42, 0, 0, 42]),
            (85, false, true, [42, 0, 10, 52]),
            (0, false, false, [0, 0, 0, 0]),
            (30, true, false, [15, 3, 0, 18]),
        ];
        for (score, perfect, first, [base, bonus, today, total]) in cases {
            let quality = if perfect {
                CompletionQuality::Perfect
            } else {
                CompletionQuality::Imperfect
            };
            let first_of_day = if first {
                FirstOfDay::First
            } else {
                FirstOfDay::Repeat
            };
            let xp = XPCalculator::training_xp_components(score, quality, first_of_day);
            assert_eq!(
                (
                    xp.base_xp,
                    xp.perfect_bonus,
                    xp.first_today_bonus,
                    xp.total_base_xp
                ),
                (base, bonus, today, total),
                "score={score} perfect={perfect} first={first}"
            );
        }
    }

    #[test]
    fn golden_arcade_scenario_xp() {
        for (streak, expected) in [(0, 15), (1, 15), (2, 17), (5, 23), (10, 33)] {
            assert_eq!(
                XPCalculator::arcade_scenario_xp(streak),
                expected,
                "streak={streak}"
            );
        }
    }

    #[test]
    fn golden_review_session_xp() {
        let cases = [
            (0, 0, 0),
            (1, 1, 30),
            (1, 0, 10),
            (5, 3, 62),
            (7, 4, 81),
            (10, 10, 120),
            (3, 1, 36),
            (6, 5, 76),
        ];
        for (completed, recalled, expected) in cases {
            assert_eq!(
                XPCalculator::review_session_xp(completed, recalled),
                expected,
                "completed={completed} recalled={recalled}"
            );
        }
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_new_profile_defaults() {
        let profile = UserProfile::new();
        assert_eq!(profile.level(), 1);
        assert_eq!(profile.total_xp, 0);
        assert_eq!(profile.current_streak, 0);
        assert_eq!(profile.longest_streak, 0);
        assert!(profile.achievements_unlocked.is_empty());
        assert!(profile.daily_quests.is_empty());
        assert!(!profile.streak_freeze_available);
    }

    #[test]
    fn test_add_xp_levels_up() {
        let mut profile = UserProfile::new();

        // Add 100 XP - should level up from 1 to 2
        let leveled_up = profile.add_xp(100);
        assert!(leveled_up);
        assert_eq!(profile.level(), 2);
        assert_eq!(profile.total_xp, 100);

        // Add more XP without leveling
        let leveled_up = profile.add_xp(50);
        assert!(!leveled_up);
        assert_eq!(profile.level(), 2);
        assert_eq!(profile.total_xp, 150);
    }

    #[test]
    fn test_xp_progress() {
        let mut profile = UserProfile::new();

        // 50 out of 100 XP to level 2
        profile.add_xp(50);
        assert_eq!(profile.xp_progress(), 0.5);

        // Complete level 2
        profile.add_xp(50);
        assert_eq!(profile.xp_progress(), 0.0); // Reset at new level
    }

    #[test]
    fn test_xp_calculator_level_formula() {
        assert_eq!(XPCalculator::xp_for_level(1), 0);
        assert_eq!(XPCalculator::xp_for_level(2), 100);
        assert_eq!(XPCalculator::xp_for_level(3), 283); // 100 * 2^1.5 = 282.8 → 283 (rounded)

        // Level 5 should be 100 * 4^1.5 = 100 * 8 = 800
        let level5_xp = XPCalculator::xp_for_level(5);
        assert_eq!(level5_xp, 800);
    }

    #[test]
    fn test_xp_calculator_level_from_xp() {
        assert_eq!(XPCalculator::level_from_xp(0), 1);
        assert_eq!(XPCalculator::level_from_xp(99), 1); // Just below threshold
        assert_eq!(XPCalculator::level_from_xp(100), 2);
        assert_eq!(XPCalculator::level_from_xp(101), 2); // Just above threshold
        assert_eq!(XPCalculator::level_from_xp(283), 3); // 283 with rounding
        assert_eq!(XPCalculator::level_from_xp(800), 5);
    }

    #[test]
    fn test_xp_calculator_roundtrip() {
        for level in 1..20 {
            let xp = XPCalculator::xp_for_level(level);
            let calculated_level = XPCalculator::level_from_xp(xp);
            assert_eq!(calculated_level, level);
        }
    }

    #[test]
    fn test_achievement_tracking() {
        let mut profile = UserProfile::new();

        assert!(!profile.has_achievement(&AchievementId::FirstPerfect));

        let newly_unlocked = profile.unlock_achievement(AchievementId::FirstPerfect);
        assert!(newly_unlocked);
        assert!(profile.has_achievement(&AchievementId::FirstPerfect));

        // Try unlocking again
        let newly_unlocked = profile.unlock_achievement(AchievementId::FirstPerfect);
        assert!(!newly_unlocked); // Already had it
    }

    #[test]
    fn test_quest_completion_tracking() {
        let mut profile = UserProfile::new();

        assert!(!profile.is_quest_completed(&qid("quest_1")));
        assert!(!profile.complete_quest(&qid("quest_1")));

        profile.daily_quests.push(crate::testing::quest(
            qid("quest_1"),
            crate::gamification::QuestType::ScenarioCompletion {
                progress: crate::testing::progress(1, 0),
            },
            25,
        ));
        assert!(!profile.is_quest_completed(&qid("quest_1")));
        assert!(profile.complete_quest(&qid("quest_1")));
        assert!(profile.is_quest_completed(&qid("quest_1")));
        assert_eq!(profile.completed_quests_today().count(), 1);
    }

    #[test]
    #[expect(
        clippy::assert_is_empty,
        reason = "assert!(x.is_empty()) reads better than the machine fix"
    )]
    fn test_reset_daily_quests() {
        let mut profile = UserProfile::new();

        profile.daily_quests.push(crate::testing::quest(
            qid("quest_1"),
            crate::gamification::QuestType::ScenarioCompletion {
                progress: crate::testing::progress(1, 0),
            },
            25,
        ));
        assert!(profile.complete_quest(&qid("quest_1")));
        assert!(profile.is_quest_completed(&qid("quest_1")));

        profile.reset_daily_quests(Timestamp::now());
        assert!(!profile.is_quest_completed(&qid("quest_1")));
        assert!(profile.daily_quests.is_empty());
    }

    /// #660 FR-003: a refresh never moves the stored refresh instant backward.
    #[test]
    fn test_reset_daily_quests_never_rewinds_the_refresh_instant() {
        let mut profile = UserProfile::new();
        let ahead = Timestamp::now().plus_days(1);
        profile.set_last_quest_refresh(ahead);

        profile.reset_daily_quests(Timestamp::now());

        assert_eq!(profile.last_quest_refresh(), ahead);
    }

    #[test]
    fn test_minigame_xp_calculation() {
        // Low score, low level, low streak
        let xp = XPCalculator::minigame_xp(1000, 1, 2);
        assert_eq!(xp, 20); // 10 (score) + 10 (level) + 0 (streak < 5) = 20

        // Medium score, medium level, medium streak
        let xp = XPCalculator::minigame_xp(5000, 3, 10);
        assert_eq!(xp, 110); // 50 + 30 + 30 = 110

        // High score, high level, high streak
        let xp = XPCalculator::minigame_xp(10000, 5, 25);
        assert_eq!(xp, 225); // 100 + 50 + 75 = 225

        // Perfect game example
        let xp = XPCalculator::minigame_xp(50000, 10, 100);
        assert_eq!(xp, 900); // 500 + 100 + 300 = 900

        // Edge case: zero score
        let xp = XPCalculator::minigame_xp(0, 1, 0);
        assert_eq!(xp, 10); // 10 (level only)
    }

    #[test]
    fn test_minigame_high_score_tracking() {
        let mut profile = UserProfile::new();
        assert_eq!(profile.minigame_high_score, 0);
        assert_eq!(profile.minigame_best_streak, 0);

        profile.minigame_high_score = 5000;
        profile.minigame_best_streak = 15;

        assert_eq!(profile.minigame_high_score, 5000);
        assert_eq!(profile.minigame_best_streak, 15);
    }

    #[test]
    fn test_minigame_games_played_default() {
        let profile = UserProfile::new();
        assert_eq!(profile.minigame_games_played, 0);
    }

    #[test]
    fn test_minigame_games_played_saturates_at_max() {
        let mut profile = UserProfile::new();
        profile.minigame_games_played = u32::MAX;
        profile.minigame_games_played = profile.minigame_games_played.saturating_add(1);
        assert_eq!(profile.minigame_games_played, u32::MAX);
    }

    #[test]
    fn test_sound_config_persisted_in_profile() {
        use crate::sound::{SoundConfig, Volume};

        let mut profile = UserProfile::new();
        profile.sound_config = SoundConfig::new(Volume::new(0.3), false);

        // Serialize and deserialize (TOML is the actual format)
        let toml = toml::to_string(&profile).unwrap();
        let restored: UserProfile = toml::from_str(&toml).unwrap();

        assert!((restored.sound_config.volume().get() - 0.3).abs() < f32::EPSILON);
        assert!(!restored.sound_config.enabled());
    }

    // CR-016: Test backward compatibility with old profile format (missing game mode fields)
    #[test]
    fn test_profile_game_mode_fields_backward_compat() {
        // Create a full profile, serialize it, then verify game mode fields can be absent
        let mut profile = UserProfile::new();
        profile.set_total_xp(crate::gamification::XPCalculator::xp_for_level(5));
        profile.total_xp = 1000;
        profile.current_streak = 3;
        profile.survival_best_level = 10;
        profile.survival_best_scenarios = 25;

        // Serialize
        let toml_str = toml::to_string(&profile).unwrap();
        assert!(toml_str.contains("survival_best_level"));

        // Now deserialize back
        let restored: UserProfile = toml::from_str(&toml_str).unwrap();

        // Verify original fields are loaded
        assert_eq!(restored.level(), 5);
        assert_eq!(restored.total_xp, 1000);
        assert_eq!(restored.current_streak, 3);

        // Verify new game mode fields are loaded correctly
        assert_eq!(restored.survival_best_level, 10);
        assert_eq!(restored.survival_best_scenarios, 25);

        // Verify defaults work for challenge_progress (via #[serde(default)])
        assert_eq!(restored.challenge_progress.attempts_used_today, 0);
    }

    /// Regression test for #376: a non-default `challenge_progress` must survive
    /// a real `ProfileStorage::save`/`load` round-trip (the actual persisted
    /// format, JSON via `profile.json`), not just a bare TOML round-trip of
    /// `ChallengeProgress` in isolation.
    #[test]
    fn test_challenge_progress_persists_through_profile_storage_round_trip() {
        use crate::gamification::ProfileStorage;

        let mut profile = UserProfile::new();
        let today = crate::testing::today();
        profile.challenge_progress.start_attempt(today);
        profile.challenge_progress.start_attempt(today);
        profile.challenge_progress.record_result(4200, 7);

        let storage = ProfileStorage::for_test();
        storage.save(&profile).unwrap();
        let restored = storage.load().unwrap();

        assert_eq!(restored.challenge_progress.attempts_used_today, 2);
        assert_eq!(restored.challenge_progress.total_challenges_attempted, 2);
        assert_eq!(restored.challenge_progress.best_score_today, 4200);
        assert_eq!(restored.challenge_progress.best_scenarios_today, 7);
        assert_eq!(restored.challenge_progress.all_time_best_score, 4200);
        assert_eq!(restored.challenge_progress.all_time_best_scenarios, 7);
    }

    /// Regression test for #450: `level` far above what `total_xp` supports
    /// must not panic `xp_progress`/`xp_in_level` (debug overflow) or leave
    /// the bar out of range.
    #[test]
    fn test_xp_progress_inconsistent_level_never_panics_or_leaves_range() {
        for total_xp in [0, 1, 99, 1_000_000, u64::MAX / 2, u64::MAX] {
            let mut profile = UserProfile::new();
            profile.set_total_xp(total_xp);
            let level = profile.level();

            let progress = profile.xp_progress();
            assert!(
                (0.0..=1.0).contains(&progress),
                "({level}, {total_xp}) -> {progress}"
            );
            let span = XPCalculator::xp_for_level(level.saturating_add(1))
                .saturating_sub(XPCalculator::xp_for_level(level));
            assert!(profile.xp_in_level() <= span);
        }
    }

    #[test]
    fn test_xp_progress_unchanged_for_consistent_profile() {
        let mut profile = UserProfile::new();
        profile.add_xp(150);
        assert_eq!(profile.level(), 2);
        assert_eq!(profile.xp_in_level(), 50);
        assert!((profile.xp_progress() - 50.0 / 183.0).abs() < 1e-9);
    }

    #[test]
    fn level_is_derived_from_total_xp() {
        let mut profile = UserProfile::new();
        assert_eq!(profile.level(), 1);
        profile.set_total_xp(crate::gamification::XPCalculator::xp_for_level(50));

        profile.set_total_xp(1_000_000);
        assert_eq!(profile.level(), XPCalculator::level_from_xp(1_000_000));
    }

    #[test]
    fn level_progress_matches_every_screen_example() {
        let at = |level, total_xp| {
            let progress = LevelProgress::at(level, total_xp);
            (progress.earned(), progress.span(), progress.percent())
        };
        assert_eq!(at(1, 50), (50, 100, 50));
        assert_eq!(at(22, 9822), (199, 696, 28));
        assert_eq!(at(2, 100), (0, 183, 0));
        assert_eq!(at(100, 1_000_000), (1496, 1496, 100));
    }

    #[test]
    fn level_progress_span_zero_is_full() {
        let progress = LevelProgress::new(7, 0);
        assert_eq!((progress.earned(), progress.span()), (0, 0));
        assert_eq!(progress.ratio(), 1.0);
        assert_eq!(progress.percent(), 100);
    }

    proptest::proptest! {
        #[test]
        fn level_progress_stays_within_span(level in proptest::num::u32::ANY, total_xp in proptest::num::u64::ANY) {
            let progress = LevelProgress::at(level, total_xp);
            proptest::prop_assert!(progress.earned() <= progress.span());
            proptest::prop_assert!((0.0..=1.0).contains(&progress.ratio()));
            proptest::prop_assert!(progress.percent() <= 100);
        }
    }
}
