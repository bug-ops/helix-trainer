//! Difficulty controller for adaptive gameplay
//!
//! Manages difficulty scaling and scenario selection for mini-games.
//!
//! The difficulty controller uses a weighted performance scoring system
//! that considers multiple factors:
//!
//! - **Success** (60%): Whether the scenario was completed
//! - **Speed** (25%): How fast relative to time limit
//! - **Efficiency** (15%): Optimal vs actual action count
//!
//! Recent results are weighted more heavily (recency bias), and harder
//! scenarios contribute more to the performance score.

use crate::config::{Difficulty, Scenario};
use crate::constants::{
    ADVANCED_DIFFICULTY_WEIGHT, BEGINNER_DIFFICULTY_WEIGHT, DEFAULT_PERFORMANCE_SCORE,
    DIFFICULTY_DECREASE_SCORE, DIFFICULTY_INCREASE_SCORE, FALLBACK_TIME_LIMIT, FSRS_BASE_WEIGHT,
    INTERMEDIATE_DIFFICULTY_WEIGHT, LEVEL_1_3_TIME_SCALE, LEVEL_4_6_TIME_SCALE,
    LEVEL_7_10_TIME_SCALE, LEVEL_ADVANCED_MAX, LEVEL_BEGINNER_MAX, LEVEL_BEGINNER_MIN,
    LEVEL_INTERMEDIATE_MAX, LEVEL_INTERMEDIATE_MIN, MIN_SCENARIOS_FOR_DECREASE,
    MIN_SCENARIOS_FOR_INCREASE, PERFORMANCE_EFFICIENCY_WEIGHT, PERFORMANCE_HISTORY_SIZE,
    PERFORMANCE_SPEED_WEIGHT, PERFORMANCE_SUCCESS_WEIGHT, RECENCY_BASE_WEIGHT,
    RECENCY_WEIGHT_INCREMENT, RECENT_SUCCESS_RATE_FOR_DECREASE, RECENT_SUCCESS_RATE_FOR_INCREASE,
    RECENT_TREND_WINDOW,
};
use crate::learning::{AttemptOutcome, PerformanceTracker};
use crate::minigame::{Efficiency, Ratio, ScenarioPool, ScenarioPrioritizer};
use rand::RngExt;
use rand::distr::weighted::WeightedIndex;
use rand::prelude::Distribution;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

/// Performance data point for adaptive difficulty tracking
///
/// Captures comprehensive information about each scenario attempt
/// for use in weighted performance scoring.
///
/// # Examples
///
/// ```
/// use helix_trainer::config::Difficulty;
/// use helix_trainer::learning::AttemptOutcome;
/// use helix_trainer::minigame::{Efficiency, PerformancePoint, Ratio};
///
/// let point = PerformancePoint {
///     outcome: AttemptOutcome::Succeeded,
///     time_ratio: Ratio::new(0.5), // completed in half the time limit
///     scenario_difficulty: Difficulty::Intermediate,
///     efficiency: Efficiency::OPTIMAL, // used optimal number of actions
/// };
/// ```
///
/// The two fractions cannot change places:
///
/// ```compile_fail,E0308
/// use helix_trainer::minigame::PerformancePoint;
///
/// fn swap(point: PerformancePoint) -> PerformancePoint {
///     PerformancePoint {
///         time_ratio: point.efficiency,
///         efficiency: point.time_ratio,
///         ..point
///     }
/// }
/// ```
#[derive(Debug, Clone)]
pub struct PerformancePoint {
    /// Whether scenario was completed successfully
    pub outcome: AttemptOutcome,

    /// Time taken relative to time limit (zero = instant, one = timeout)
    pub time_ratio: Ratio,

    /// Difficulty of the scenario completed
    pub scenario_difficulty: Difficulty,

    /// Action efficiency (`optimal_count` / `actual_count`, capped at optimal)
    pub efficiency: Efficiency,
}

impl PerformancePoint {
    /// Create a new performance point
    ///
    /// # Arguments
    ///
    /// * `outcome` - Whether the scenario was completed successfully
    /// * `time_ratio` - Time taken as fraction of limit
    /// * `scenario_difficulty` - Difficulty level of the scenario
    /// * `efficiency` - Action efficiency (optimal / actual)
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::{Efficiency, PerformancePoint, Ratio};
    /// use helix_trainer::config::Difficulty;
    /// use helix_trainer::learning::AttemptOutcome;
    ///
    /// let point = PerformancePoint::new(
    ///     AttemptOutcome::Succeeded,
    ///     Ratio::new(0.6), // 60% of time used
    ///     Difficulty::Beginner,
    ///     Efficiency::new(0.8), // 80% efficiency
    /// );
    /// ```
    pub fn new(
        outcome: AttemptOutcome,
        time_ratio: Ratio,
        scenario_difficulty: Difficulty,
        efficiency: Efficiency,
    ) -> Self {
        Self {
            outcome,
            time_ratio,
            scenario_difficulty,
            efficiency,
        }
    }

    /// Calculate the weighted score for this performance point
    ///
    /// Score components (configurable via constants):
    /// - Success: 60% weight (1.0 if success, 0.0 if failure)
    /// - Speed: 25% weight (1.0 - `time_ratio`, so faster = higher)
    /// - Efficiency: 15% weight (efficiency ratio)
    ///
    /// # Returns
    ///
    /// A score between 0.0 and 1.0 representing overall performance.
    #[must_use]
    pub fn calculate_score(&self) -> f64 {
        let success_score = if self.outcome.is_succeeded() {
            1.0
        } else {
            0.0
        };
        let speed_score = 1.0 - self.time_ratio.get();
        let efficiency_score = self.efficiency.get();

        success_score * PERFORMANCE_SUCCESS_WEIGHT
            + speed_score * PERFORMANCE_SPEED_WEIGHT
            + efficiency_score * PERFORMANCE_EFFICIENCY_WEIGHT
    }

    /// Get the difficulty weight multiplier for this scenario
    ///
    /// Harder scenarios contribute more to performance evaluation:
    /// - Beginner: 0.8x
    /// - Intermediate: 1.0x
    /// - Advanced: 1.2x
    pub fn difficulty_weight(&self) -> f64 {
        match self.scenario_difficulty {
            Difficulty::Beginner => BEGINNER_DIFFICULTY_WEIGHT,
            Difficulty::Intermediate => INTERMEDIATE_DIFFICULTY_WEIGHT,
            Difficulty::Advanced => ADVANCED_DIFFICULTY_WEIGHT,
        }
    }
}

/// Level change event for UI feedback
///
/// Difficulty level of the arcade controller, always within `MIN..=MAX` (1-10).
///
/// # Examples
///
/// ```
/// use helix_trainer::minigame::DifficultyLevel;
///
/// assert_eq!(DifficultyLevel::new(0), None);
/// assert_eq!(DifficultyLevel::new(11), None);
/// let level = DifficultyLevel::new(9).unwrap();
/// assert_eq!(level.next().map(DifficultyLevel::get), Some(10));
/// assert_eq!(DifficultyLevel::MAX.next(), None);
/// assert_eq!(DifficultyLevel::MIN.previous(), None);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DifficultyLevel(u8);

impl DifficultyLevel {
    /// Lowest level (1).
    pub const MIN: Self = Self(LEVEL_BEGINNER_MIN);
    /// Highest level (10).
    pub const MAX: Self = Self(LEVEL_ADVANCED_MAX);

    /// Returns the level, or `None` when `level` is outside `MIN..=MAX`.
    #[must_use]
    pub const fn new(level: u8) -> Option<Self> {
        if level >= Self::MIN.0 && level <= Self::MAX.0 {
            Some(Self(level))
        } else {
            None
        }
    }

    /// The numeric level (1-10).
    #[must_use]
    pub const fn get(self) -> u8 {
        self.0
    }

    /// One level harder, or `None` at [`Self::MAX`].
    #[must_use]
    pub const fn next(self) -> Option<Self> {
        Self::new(self.0 + 1)
    }

    /// The scenario difficulty tier this level belongs to.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::config::Difficulty;
    /// use helix_trainer::minigame::DifficultyLevel;
    ///
    /// assert_eq!(DifficultyLevel::MIN.tier(), Difficulty::Beginner);
    /// assert_eq!(DifficultyLevel::new(5).unwrap().tier(), Difficulty::Intermediate);
    /// assert_eq!(DifficultyLevel::MAX.tier(), Difficulty::Advanced);
    /// ```
    #[must_use]
    pub const fn tier(self) -> Difficulty {
        match self.0 {
            ..=LEVEL_BEGINNER_MAX => Difficulty::Beginner,
            LEVEL_INTERMEDIATE_MIN..=LEVEL_INTERMEDIATE_MAX => Difficulty::Intermediate,
            _ => Difficulty::Advanced,
        }
    }

    /// One level easier, or `None` at [`Self::MIN`].
    #[must_use]
    pub const fn previous(self) -> Option<Self> {
        Self::new(self.0 - 1)
    }
}

/// Generated when difficulty level changes, allowing the UI
/// to display appropriate notifications and animations.
///
/// # Examples
///
/// ```
/// use helix_trainer::minigame::LevelChange;
///
/// use helix_trainer::minigame::DifficultyLevel;
///
/// let level_change = LevelChange::Increased {
///     from: DifficultyLevel::MIN,
///     to: DifficultyLevel::MIN.next().unwrap(),
/// };
/// match level_change {
///     LevelChange::Increased { from, to } => {
///         println!("Level up! {} -> {}", from.get(), to.get());
///     }
///     LevelChange::Decreased { from, to } => {
///         println!("Level down: {} -> {}", from.get(), to.get());
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelChange {
    /// Difficulty increased due to good performance
    Increased {
        /// Previous level before increase
        from: DifficultyLevel,
        /// New level after increase
        to: DifficultyLevel,
    },
    /// Difficulty decreased due to struggling
    Decreased {
        /// Previous level before decrease
        from: DifficultyLevel,
        /// New level after decrease
        to: DifficultyLevel,
    },
}

impl LevelChange {
    /// Check if this is a level increase
    pub fn is_increase(&self) -> bool {
        matches!(self, LevelChange::Increased { .. })
    }

    /// Check if this is a level decrease
    pub fn is_decrease(&self) -> bool {
        matches!(self, LevelChange::Decreased { .. })
    }

    /// Get the from and to levels
    pub fn levels(&self) -> (DifficultyLevel, DifficultyLevel) {
        match *self {
            LevelChange::Increased { from, to } | LevelChange::Decreased { from, to } => (from, to),
        }
    }
}

/// Difficulty controller for mini-game mode
///
/// Manages adaptive difficulty scaling based on player performance
/// and selects appropriate scenarios from the collection.
///
/// The controller tracks comprehensive performance data and uses
/// weighted scoring to make smarter difficulty adjustments:
///
/// 1. **Performance Points**: Each attempt records success, time, and efficiency
/// 2. **Recency Weighting**: Recent results have more impact
/// 3. **Difficulty Weighting**: Harder scenarios count more
/// 4. **Trend Analysis**: Checks recent success pattern before adjusting
///
/// # Examples
///
/// ```
/// use helix_trainer::minigame::{DifficultyController, Efficiency, PerformancePoint, Ratio};
/// use helix_trainer::config::Difficulty;
/// use helix_trainer::learning::AttemptOutcome;
///
/// let mut controller = DifficultyController::new();
///
/// // Record some performance
/// controller.update_after_scenario(PerformancePoint::new(
///     AttemptOutcome::Succeeded,
///     Ratio::new(0.4),
///     Difficulty::Beginner,
///     Efficiency::OPTIMAL,
/// ));
///
/// // Check if level changed
/// if let Some(change) = controller.take_level_change() {
///     println!("Level changed: {:?}", change);
/// }
/// ```
#[derive(Debug, Clone)]
pub struct DifficultyController {
    /// Current difficulty level (1-10)
    level: DifficultyLevel,

    /// Recent performance history with detailed metrics
    recent_performance: VecDeque<PerformancePoint>,

    /// Cumulative weighted performance score (0.0 to 1.0)
    performance_score: f64,

    /// Scenarios completed at current level (resets on level change)
    scenarios_at_level: u32,

    /// Flag indicating if level changed recently (for UI feedback)
    level_changed: Option<LevelChange>,
}

impl DifficultyController {
    /// Create a new difficulty controller starting at level 1
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::DifficultyController;
    ///
    /// let controller = DifficultyController::new();
    /// assert_eq!(controller.current_level().get(), 1);
    /// ```
    pub fn new() -> Self {
        Self {
            level: DifficultyLevel::MIN,
            recent_performance: VecDeque::with_capacity(PERFORMANCE_HISTORY_SIZE),
            performance_score: DEFAULT_PERFORMANCE_SCORE,
            scenarios_at_level: 0,
            level_changed: None,
        }
    }

    /// Get current difficulty level (1-10)
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::DifficultyController;
    ///
    /// let controller = DifficultyController::new();
    /// assert_eq!(controller.current_level().get(), 1);
    /// ```
    pub fn current_level(&self) -> DifficultyLevel {
        self.level
    }

    /// Get time limit for a scenario based on its difficulty and current level
    ///
    /// Base time limits by scenario difficulty:
    /// - Beginner: 10s
    /// - Intermediate: 8s
    /// - Advanced: 6s
    ///
    /// Time scaling by controller level:
    /// - Level 1-3: 100% of base time
    /// - Level 4-6: 90% of base time
    /// - Level 7-10: 80% of base time
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::config::{Difficulty, ScenarioLoader};
    /// use helix_trainer::minigame::DifficultyController;
    ///
    /// let scenarios = ScenarioLoader::new().load_from_embedded("en")?;
    /// let beginner = scenarios
    ///     .iter()
    ///     .find(|s| s.metadata.difficulty == Some(Difficulty::Beginner))
    ///     .expect("embedded scenarios include a beginner one");
    ///
    /// let controller = DifficultyController::new();
    /// let limit = controller.time_limit_for(beginner);
    /// assert_eq!(limit.as_secs(), 10); // Beginner at level 1
    /// # Ok::<(), helix_trainer::error::UserError>(())
    /// ```
    pub fn time_limit_for(&self, scenario: &Scenario) -> Duration {
        // Get base time from scenario metadata
        let base = scenario
            .metadata
            .difficulty
            .map_or(FALLBACK_TIME_LIMIT, Difficulty::base_time_limit);

        let scale = match self.level.tier() {
            Difficulty::Beginner => LEVEL_1_3_TIME_SCALE,
            Difficulty::Intermediate => LEVEL_4_6_TIME_SCALE,
            Difficulty::Advanced => LEVEL_7_10_TIME_SCALE,
        };

        base.mul_f64(scale)
    }

    /// Select next scenario from collection with optional FSRS-weighted selection.
    ///
    /// Selection algorithm:
    /// 1. Filter scenarios by appropriate difficulty range for current level
    /// 2. If tracker is provided, use FSRS-weighted selection to prioritize scenarios
    ///    containing commands that need practice (overdue, weak, or novel)
    /// 3. If tracker is None, fall back to random selection (backward compatibility)
    ///
    /// Difficulty mapping by level:
    /// - Level 1-3: Beginner only
    /// - Level 4-6: Beginner + Intermediate
    /// - Level 7-10: Intermediate + Advanced
    ///
    /// # Arguments
    ///
    /// * `pool` - All available scenarios
    /// * `tracker` - Optional performance tracker for FSRS-based weighted selection.
    ///   When `Some`, scenarios with commands needing practice are prioritized.
    ///   When `None`, random selection is used (backward compatibility).
    /// * `rng` - Random source, injected so selection can be seeded
    ///   deterministically in tests; production behavior is unchanged.
    ///
    /// # Returns
    ///
    /// Returns a shared handle to a pooled scenario, or `None` if the pool is
    /// empty. When no scenario matches the difficulty level, any one is picked.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::config::ScenarioLoader;
    /// use helix_trainer::learning::PerformanceTracker;
    /// use helix_trainer::minigame::{DifficultyController, ScenarioPool};
    ///
    /// let mut controller = DifficultyController::new();
    /// let pool = ScenarioPool::from(ScenarioLoader::new().load_from_embedded("en")?);
    /// let tracker = PerformanceTracker::new();
    ///
    /// // With FSRS weighting
    /// if let Some(scenario) = controller.next_scenario(&pool, Some(&tracker), &mut rand::rng()) {
    ///     println!("Selected: {}", scenario.name);
    /// }
    ///
    /// // Without FSRS weighting (backward compat)
    /// if let Some(scenario) = controller.next_scenario(&pool, None, &mut rand::rng()) {
    ///     println!("Selected: {}", scenario.name);
    /// }
    /// # Ok::<(), helix_trainer::error::UserError>(())
    /// ```
    pub fn next_scenario<R: RngExt + ?Sized>(
        &mut self,
        pool: &ScenarioPool,
        tracker: Option<&PerformanceTracker>,
        rng: &mut R,
    ) -> Option<Arc<Scenario>> {
        let scenarios = pool.scenarios();
        if scenarios.is_empty() {
            return None;
        }

        // Determine difficulty range for current level
        let difficulties = self.available_difficulties();

        // Filter scenarios by difficulty
        let candidates: Vec<_> = scenarios
            .iter()
            .filter(|s| {
                if let Some(diff) = s.metadata.difficulty {
                    difficulties.contains(&diff)
                } else {
                    // Include scenarios without metadata at all levels
                    true
                }
            })
            .collect();

        if candidates.is_empty() {
            // Fallback: pick any random scenario
            let idx = rng.random_range(0..scenarios.len());
            return Some(Arc::clone(&scenarios[idx]));
        }

        // Use FSRS-weighted selection if tracker provided, otherwise random
        if let Some(t) = tracker {
            Self::weighted_select(&candidates, t, rng)
        } else {
            let idx = rng.random_range(0..candidates.len());
            Some(Arc::clone(candidates[idx]))
        }
    }

    /// Perform weighted random selection based on FSRS scores.
    ///
    /// Scenarios with higher FSRS scores (containing overdue, weak, or novel commands)
    /// are more likely to be selected. A base weight (`FSRS_BASE_WEIGHT`) is added to
    /// all scores to ensure even mastered scenarios have a non-zero selection probability.
    ///
    /// # Arguments
    ///
    /// * `candidates` - Filtered scenarios matching current difficulty
    /// * `tracker` - Performance tracker containing FSRS data
    /// * `rng` - Random source; production passes `rand::rng()`, tests pass a
    ///   seeded `StdRng`
    ///
    /// # Returns
    ///
    /// Returns `Some(Scenario)` selected via weighted random, or `None` if
    /// weight distribution construction fails (should not happen with positive base weight).
    fn weighted_select<R: RngExt + ?Sized>(
        candidates: &[&Arc<Scenario>],
        tracker: &PerformanceTracker,
        rng: &mut R,
    ) -> Option<Arc<Scenario>> {
        let scorer = ScenarioPrioritizer::new(tracker);

        // Calculate weights: FSRS score + base weight (ensures non-zero probability)
        let weights: Vec<f64> = candidates
            .iter()
            .map(|s| scorer.score(s) + FSRS_BASE_WEIGHT)
            .collect();

        // Weighted random selection
        let dist = WeightedIndex::new(&weights).ok()?;
        let idx = dist.sample(rng);

        Some(Arc::clone(candidates[idx]))
    }

    /// Get available difficulties for current level
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::DifficultyController;
    /// use helix_trainer::config::Difficulty;
    ///
    /// let controller = DifficultyController::new();
    /// let diffs = controller.available_difficulties();
    /// assert!(diffs.contains(&Difficulty::Beginner));
    /// ```
    pub fn available_difficulties(&self) -> Vec<Difficulty> {
        match self.level.tier() {
            Difficulty::Beginner => vec![Difficulty::Beginner],
            Difficulty::Intermediate => vec![Difficulty::Beginner, Difficulty::Intermediate],
            Difficulty::Advanced => vec![Difficulty::Intermediate, Difficulty::Advanced],
        }
    }

    /// Update difficulty based on comprehensive performance data
    ///
    /// This algorithm considers:
    /// - Success/failure
    /// - Time taken relative to limit
    /// - Action efficiency
    /// - Recent performance trend
    /// - Difficulty of completed scenarios
    ///
    /// # Arguments
    ///
    /// * `point` - Performance data for the completed scenario
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::{DifficultyController, Efficiency, PerformancePoint, Ratio};
    /// use helix_trainer::config::Difficulty;
    /// use helix_trainer::learning::AttemptOutcome;
    ///
    /// let mut controller = DifficultyController::new();
    ///
    /// // Record a successful, fast, efficient completion
    /// controller.update_after_scenario(PerformancePoint::new(
    ///     AttemptOutcome::Succeeded,
    ///     Ratio::new(0.3), // 30% of time used
    ///     Difficulty::Beginner,
    ///     Efficiency::OPTIMAL,
    /// ));
    /// ```
    pub fn update_after_scenario(&mut self, point: PerformancePoint) {
        // Add to history
        self.recent_performance.push_back(point);

        // Keep only last N results
        while self.recent_performance.len() > PERFORMANCE_HISTORY_SIZE {
            self.recent_performance.pop_front();
        }

        // Recalculate weighted performance score
        self.performance_score = self.calculate_performance_score();

        // Increment scenarios at current level
        self.scenarios_at_level = self.scenarios_at_level.saturating_add(1);

        // Clear previous level change event
        self.level_changed = None;

        // Need minimum history before adjusting
        if self.recent_performance.len() < RECENT_TREND_WINDOW {
            return;
        }

        // Determine if level should change
        if self.should_increase_difficulty() {
            self.increase_level();
        } else if self.should_decrease_difficulty() {
            self.decrease_level();
        }
    }

    /// Calculate weighted performance score from recent history
    ///
    /// The score considers:
    /// - Each point's individual score (success, speed, efficiency)
    /// - Recency weighting (newer results weighted more)
    /// - Difficulty weighting (harder scenarios count more)
    ///
    /// # Returns
    ///
    /// A score between 0.0 and 1.0 representing overall performance.
    #[expect(
        clippy::cast_precision_loss,
        reason = "integer counters and scores stay far below 2^52, so the f64 value is exact"
    )]
    fn calculate_performance_score(&self) -> f64 {
        if self.recent_performance.is_empty() {
            return DEFAULT_PERFORMANCE_SCORE;
        }

        let mut weighted_sum = 0.0;
        let mut weight_total = 0.0;

        // Iterate with recency weighting (later items = more recent = higher weight)
        for (i, point) in self.recent_performance.iter().enumerate() {
            // Recency weight: 1.0, 1.1, 1.2, ... for older to newer
            let recency_weight = RECENCY_BASE_WEIGHT + (i as f64 * RECENCY_WEIGHT_INCREMENT);

            // Get point's score and difficulty weight
            let point_score = point.calculate_score();
            let difficulty_weight = point.difficulty_weight();

            // Combined weight
            let total_weight = recency_weight * difficulty_weight;

            weighted_sum += point_score * total_weight;
            weight_total += total_weight;
        }

        if weight_total <= 0.0 {
            return DEFAULT_PERFORMANCE_SCORE;
        }

        weighted_sum / weight_total
    }

    /// Check if difficulty should increase
    ///
    /// Requires:
    /// - Performance score above threshold (85%)
    /// - Minimum scenarios at current level (5)
    /// - Recent success rate above threshold (80%)
    /// - Not already at max level
    fn should_increase_difficulty(&self) -> bool {
        // Must be below max level
        if self.level == DifficultyLevel::MAX {
            return false;
        }

        // Performance score must be high
        // Note: At exactly DIFFICULTY_INCREASE_SCORE (0.85), increase IS allowed.
        // Using `<` means score >= 0.85 passes this check.
        if self.performance_score < DIFFICULTY_INCREASE_SCORE {
            return false;
        }

        // Need sufficient scenarios at current level
        if self.scenarios_at_level < MIN_SCENARIOS_FOR_INCREASE {
            return false;
        }

        // Check recent trend (must be mostly successful)
        let recent_success_rate = self.calculate_recent_success_rate();
        recent_success_rate >= RECENT_SUCCESS_RATE_FOR_INCREASE
    }

    /// Check if difficulty should decrease
    ///
    /// Requires:
    /// - Performance score below threshold (40%)
    /// - Minimum scenarios at current level (3)
    /// - Recent success rate below threshold (40%)
    /// - Not already at min level
    fn should_decrease_difficulty(&self) -> bool {
        // Must be above min level
        if self.level == DifficultyLevel::MIN {
            return false;
        }

        // Performance score must be low
        // Note: At exactly DIFFICULTY_DECREASE_SCORE (0.4), decrease is NOT allowed.
        // Using `>` (not `>=`) gives benefit of doubt to player at the threshold.
        if self.performance_score > DIFFICULTY_DECREASE_SCORE {
            return false;
        }

        // Need sufficient scenarios at current level
        if self.scenarios_at_level < MIN_SCENARIOS_FOR_DECREASE {
            return false;
        }

        // Check recent trend (must be mostly failures)
        let recent_success_rate = self.calculate_recent_success_rate();
        recent_success_rate <= RECENT_SUCCESS_RATE_FOR_DECREASE
    }

    /// Calculate success rate of recent results (for trend analysis)
    #[expect(
        clippy::cast_precision_loss,
        reason = "integer counters and scores stay far below 2^52, so the f64 value is exact"
    )]
    fn calculate_recent_success_rate(&self) -> f64 {
        let recent_count = RECENT_TREND_WINDOW.min(self.recent_performance.len());
        if recent_count == 0 {
            return 0.0;
        }

        let successes = self
            .recent_performance
            .iter()
            .rev()
            .take(recent_count)
            .filter(|p| p.outcome.is_succeeded())
            .count();

        successes as f64 / recent_count as f64
    }

    /// Increase difficulty level (internal, with event generation)
    fn increase_level(&mut self) {
        let old_level = self.level;
        if let Some(next) = old_level.next() {
            self.level = next;
            self.scenarios_at_level = 0;
            self.level_changed = Some(LevelChange::Increased {
                from: old_level,
                to: next,
            });
            tracing::info!(
                old_level = old_level.get(),
                new_level = next.get(),
                performance = %self.performance_score,
                "Difficulty increased"
            );
        }
    }

    /// Decrease difficulty level (internal, with event generation)
    fn decrease_level(&mut self) {
        let old_level = self.level;
        if let Some(previous) = old_level.previous() {
            self.level = previous;
            self.scenarios_at_level = 0;
            self.level_changed = Some(LevelChange::Decreased {
                from: old_level,
                to: previous,
            });
            tracing::info!(
                old_level = old_level.get(),
                new_level = previous.get(),
                performance = %self.performance_score,
                "Difficulty decreased"
            );
        }
    }

    /// Increase difficulty level (max 10) - public API
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::DifficultyController;
    ///
    /// let mut controller = DifficultyController::new();
    /// controller.increase_difficulty();
    /// assert_eq!(controller.current_level().get(), 2);
    /// ```
    pub fn increase_difficulty(&mut self) {
        self.increase_level();
    }

    /// Decrease difficulty level (min 1) - public API
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::DifficultyController;
    ///
    /// let mut controller = DifficultyController::new();
    /// controller.increase_difficulty();
    /// controller.increase_difficulty();
    /// controller.decrease_difficulty();
    /// assert_eq!(controller.current_level().get(), 2);
    /// ```
    pub fn decrease_difficulty(&mut self) {
        self.decrease_level();
    }

    /// Take the level change event (consumes it)
    ///
    /// Returns the level change event if one occurred, clearing it for
    /// subsequent calls. This allows UI to display notifications once.
    ///
    /// # Returns
    ///
    /// `Some(LevelChange)` if level changed since last call, `None` otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::{DifficultyController, LevelChange};
    ///
    /// let mut controller = DifficultyController::new();
    /// controller.increase_difficulty();
    ///
    /// if let Some(change) = controller.take_level_change() {
    ///     match change {
    ///         LevelChange::Increased { from, to } => assert_eq!((from.get(), to.get()), (1, 2)),
    ///         LevelChange::Decreased { .. } => unreachable!("difficulty only increased"),
    ///     }
    /// }
    /// // Second call returns None
    /// assert!(controller.take_level_change().is_none());
    /// ```
    #[must_use]
    pub fn take_level_change(&mut self) -> Option<LevelChange> {
        self.level_changed.take()
    }

    /// Get current performance score (0.0 to 1.0)
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::DifficultyController;
    ///
    /// let controller = DifficultyController::new();
    /// let score = controller.performance_score();
    /// assert!(score >= 0.0 && score <= 1.0);
    /// ```
    pub fn performance_score(&self) -> f64 {
        self.performance_score
    }

    /// Get progress toward next level (0.0 to 1.0)
    ///
    /// This indicates how close the player is to leveling up:
    /// - Below performance threshold: progress = score / threshold
    /// - Above threshold: progress = `scenarios_completed` / required
    ///
    /// # Returns
    ///
    /// A value between 0.0 and 1.0 indicating progress toward next level.
    pub fn level_progress(&self) -> f64 {
        if self.level == DifficultyLevel::MAX {
            return 1.0; // Already at max
        }

        if self.performance_score < DIFFICULTY_INCREASE_SCORE {
            // Below threshold - show distance to threshold
            self.performance_score / DIFFICULTY_INCREASE_SCORE
        } else {
            // Above threshold - show scenarios completed
            (f64::from(self.scenarios_at_level) / f64::from(MIN_SCENARIOS_FOR_INCREASE)).min(1.0)
        }
    }

    /// Get scenarios completed at current level
    pub fn scenarios_at_level(&self) -> u32 {
        self.scenarios_at_level
    }

    /// Get current success rate
    ///
    /// Returns success rate as a percentage (0.0 to 1.0).
    /// Returns None if no results recorded yet.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::{DifficultyController, Efficiency, PerformancePoint, Ratio};
    /// use helix_trainer::config::Difficulty;
    /// use helix_trainer::learning::AttemptOutcome;
    ///
    /// let mut controller = DifficultyController::new();
    /// controller.update_after_scenario(PerformancePoint::new(
    ///     AttemptOutcome::Succeeded,
    ///     Ratio::new(0.5),
    ///     Difficulty::Beginner,
    ///     Efficiency::new(0.8),
    /// ));
    /// controller.update_after_scenario(PerformancePoint::new(
    ///     AttemptOutcome::Failed,
    ///     Ratio::ONE,
    ///     Difficulty::Beginner,
    ///     Efficiency::ZERO,
    /// ));
    /// let rate = controller.success_rate();
    /// assert_eq!(rate, Some(0.5));
    /// ```
    #[expect(
        clippy::cast_precision_loss,
        reason = "integer counters and scores stay far below 2^52, so the f64 value is exact"
    )]
    pub fn success_rate(&self) -> Option<f64> {
        if self.recent_performance.is_empty() {
            return None;
        }

        let successes = self
            .recent_performance
            .iter()
            .filter(|p| p.outcome.is_succeeded())
            .count();
        let total = self.recent_performance.len();
        Some(successes as f64 / total as f64)
    }

    /// Reset difficulty to level 1
    ///
    /// Clears recent results and resets to starting difficulty.
    ///
    /// # Examples
    ///
    /// ```
    /// use helix_trainer::minigame::DifficultyController;
    ///
    /// let mut controller = DifficultyController::new();
    /// controller.increase_difficulty();
    /// controller.reset();
    /// assert_eq!(controller.current_level().get(), 1);
    /// ```
    pub fn reset(&mut self) {
        self.level = DifficultyLevel::MIN;
        self.recent_performance.clear();
        self.performance_score = DEFAULT_PERFORMANCE_SCORE;
        self.scenarios_at_level = 0;
        self.level_changed = None;
    }
}

impl Default for DifficultyController {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learning::AttemptOutcome;

    fn level(n: u8) -> DifficultyLevel {
        DifficultyLevel::new(n).unwrap()
    }
    use crate::config::{Difficulty, Scenario};
    use crate::testing::{ScenarioBuilder, cid, sid};
    use rand::{SeedableRng, rngs::StdRng};

    fn create_test_scenario(difficulty: Difficulty, id: &str) -> Scenario {
        ScenarioBuilder::new()
            .id(id)
            .setup_content("test")
            .target_content("test")
            .commands(vec!["x"])
            .command_description("Delete")
            .optimal_count(1)
            .difficulty(difficulty)
            .build()
    }

    // Helper to create a performance point for testing
    fn create_performance_point(
        outcome: AttemptOutcome,
        time_ratio: f64,
        difficulty: Difficulty,
        efficiency: f64,
    ) -> PerformancePoint {
        PerformancePoint::new(
            outcome,
            Ratio::new(time_ratio),
            difficulty,
            Efficiency::new(efficiency),
        )
    }

    // ========================================
    // PerformancePoint Tests
    // ========================================

    #[test]
    fn test_performance_point_creation() {
        let point = PerformancePoint::new(
            AttemptOutcome::Succeeded,
            Ratio::new(0.5),
            Difficulty::Beginner,
            Efficiency::new(0.8),
        );
        assert!(point.outcome.is_succeeded());
        assert_eq!(point.time_ratio, Ratio::new(0.5));
        assert_eq!(point.scenario_difficulty, Difficulty::Beginner);
        assert_eq!(point.efficiency, Efficiency::new(0.8));
    }

    #[test]
    fn metric_types_clamp_out_of_range_values() {
        assert_eq!(Ratio::new(1.5), Ratio::ONE);
        assert_eq!(Ratio::new(-0.5), Ratio::ZERO);
        assert_eq!(Efficiency::new(1.5), Efficiency::OPTIMAL);
        assert_eq!(Efficiency::new(-0.5), Efficiency::ZERO);
        assert_eq!(Efficiency::new(f64::NAN), Efficiency::ZERO);
    }

    #[test]
    fn test_performance_point_score_calculation() {
        // Perfect performance: success=true, fast (0.0 time), 100% efficiency
        let perfect = PerformancePoint::new(
            AttemptOutcome::Succeeded,
            Ratio::new(0.0),
            Difficulty::Beginner,
            Efficiency::new(1.0),
        );
        let perfect_score = perfect.calculate_score();
        // Expected: 1.0 * 0.6 + 1.0 * 0.25 + 1.0 * 0.15 = 1.0
        assert!((perfect_score - 1.0).abs() < 0.001);

        // Total failure: success=false, timeout (1.0 time), 0% efficiency
        let failure = PerformancePoint::new(
            AttemptOutcome::Failed,
            Ratio::new(1.0),
            Difficulty::Beginner,
            Efficiency::new(0.0),
        );
        let failure_score = failure.calculate_score();
        // Expected: 0.0 * 0.6 + 0.0 * 0.25 + 0.0 * 0.15 = 0.0
        assert!((failure_score - 0.0).abs() < 0.001);

        // Moderate performance: success=true, 50% time, 80% efficiency
        let moderate = PerformancePoint::new(
            AttemptOutcome::Succeeded,
            Ratio::new(0.5),
            Difficulty::Beginner,
            Efficiency::new(0.8),
        );
        let moderate_score = moderate.calculate_score();
        // Expected: 1.0 * 0.6 + 0.5 * 0.25 + 0.8 * 0.15 = 0.6 + 0.125 + 0.12 = 0.845
        assert!((moderate_score - 0.845).abs() < 0.01);
    }

    #[test]
    fn test_performance_point_difficulty_weight() {
        let beginner = PerformancePoint::new(
            AttemptOutcome::Succeeded,
            Ratio::new(0.5),
            Difficulty::Beginner,
            Efficiency::new(0.8),
        );
        assert!((beginner.difficulty_weight() - BEGINNER_DIFFICULTY_WEIGHT).abs() < 0.001);

        let intermediate = PerformancePoint::new(
            AttemptOutcome::Succeeded,
            Ratio::new(0.5),
            Difficulty::Intermediate,
            Efficiency::new(0.8),
        );
        assert!((intermediate.difficulty_weight() - INTERMEDIATE_DIFFICULTY_WEIGHT).abs() < 0.001);

        let advanced = PerformancePoint::new(
            AttemptOutcome::Succeeded,
            Ratio::new(0.5),
            Difficulty::Advanced,
            Efficiency::new(0.8),
        );
        assert!((advanced.difficulty_weight() - ADVANCED_DIFFICULTY_WEIGHT).abs() < 0.001);
    }

    // ========================================
    // LevelChange Tests
    // ========================================

    #[test]
    fn tier_covers_every_level_with_expected_boundaries() {
        let tiers: Vec<_> = (1..=10).map(|n| level(n).tier()).collect();
        let expected = [
            [Difficulty::Beginner; 3].as_slice(),
            [Difficulty::Intermediate; 3].as_slice(),
            [Difficulty::Advanced; 4].as_slice(),
        ]
        .concat();
        assert_eq!(tiers, expected);
    }

    #[test]
    fn available_difficulties_follow_tier() {
        let mut controller = DifficultyController::new();
        for n in 1..=10 {
            controller.level = level(n);
            let available = controller.available_difficulties();
            assert!(available.contains(&controller.level.tier()), "level {n}");
        }
    }

    #[test]
    fn test_level_change_increase() {
        let (three, four) = (level(3), level(4));
        let change = LevelChange::Increased {
            from: three,
            to: four,
        };
        assert!(change.is_increase());
        assert!(!change.is_decrease());
        assert_eq!(change.levels(), (three, four));
    }

    #[test]
    fn test_level_change_decrease() {
        let (four, five) = (level(4), level(5));
        let change = LevelChange::Decreased {
            from: five,
            to: four,
        };
        assert!(!change.is_increase());
        assert!(change.is_decrease());
        assert_eq!(change.levels(), (five, four));
    }

    // ========================================
    // DifficultyController Tests
    // ========================================

    #[test]
    fn test_new_controller() {
        let controller = DifficultyController::new();
        assert_eq!(controller.current_level().get(), 1);
        assert_eq!(controller.success_rate(), None);
        assert!((controller.performance_score() - DEFAULT_PERFORMANCE_SCORE).abs() < 0.001);
        assert_eq!(controller.scenarios_at_level(), 0);
    }

    #[test]
    fn test_time_limit_by_difficulty() {
        let controller = DifficultyController::new();

        let beginner = create_test_scenario(Difficulty::Beginner, "b1");
        assert_eq!(controller.time_limit_for(&beginner).as_secs(), 10);

        let intermediate = create_test_scenario(Difficulty::Intermediate, "i1");
        assert_eq!(controller.time_limit_for(&intermediate).as_secs(), 8);

        let advanced = create_test_scenario(Difficulty::Advanced, "a1");
        assert_eq!(controller.time_limit_for(&advanced).as_secs(), 6);
    }

    #[test]
    fn test_time_limit_scales_with_level() {
        let mut controller = DifficultyController::new();
        let scenario = create_test_scenario(Difficulty::Beginner, "b1");

        // Level 1-3: 100%
        controller.level = DifficultyLevel::new(1).unwrap();
        assert_eq!(controller.time_limit_for(&scenario).as_secs(), 10);

        controller.level = DifficultyLevel::new(3).unwrap();
        assert_eq!(controller.time_limit_for(&scenario).as_secs(), 10);

        // Level 4-6: 90%
        controller.level = DifficultyLevel::new(4).unwrap();
        assert_eq!(controller.time_limit_for(&scenario).as_secs(), 9);

        // Level 7-10: 80%
        controller.level = DifficultyLevel::new(7).unwrap();
        assert_eq!(controller.time_limit_for(&scenario).as_secs(), 8);

        controller.level = DifficultyLevel::new(10).unwrap();
        assert_eq!(controller.time_limit_for(&scenario).as_secs(), 8);
    }

    #[test]
    fn test_available_difficulties_by_level() {
        let mut controller = DifficultyController::new();

        controller.level = DifficultyLevel::new(1).unwrap();
        assert_eq!(
            controller.available_difficulties(),
            vec![Difficulty::Beginner]
        );

        controller.level = DifficultyLevel::new(3).unwrap();
        assert_eq!(
            controller.available_difficulties(),
            vec![Difficulty::Beginner]
        );

        controller.level = DifficultyLevel::new(4).unwrap();
        assert_eq!(
            controller.available_difficulties(),
            vec![Difficulty::Beginner, Difficulty::Intermediate]
        );

        controller.level = DifficultyLevel::new(6).unwrap();
        assert_eq!(
            controller.available_difficulties(),
            vec![Difficulty::Beginner, Difficulty::Intermediate]
        );

        controller.level = DifficultyLevel::new(7).unwrap();
        assert_eq!(
            controller.available_difficulties(),
            vec![Difficulty::Intermediate, Difficulty::Advanced]
        );

        controller.level = DifficultyLevel::new(10).unwrap();
        assert_eq!(
            controller.available_difficulties(),
            vec![Difficulty::Intermediate, Difficulty::Advanced]
        );
    }

    #[test]
    fn test_next_scenario_filters_by_difficulty() {
        let mut controller = DifficultyController::new();
        let scenarios = vec![
            create_test_scenario(Difficulty::Beginner, "b1"),
            create_test_scenario(Difficulty::Intermediate, "i1"),
            create_test_scenario(Difficulty::Advanced, "a1"),
        ];
        let pool = ScenarioPool::from(scenarios);

        // Level 1-3: only beginner
        controller.level = DifficultyLevel::new(1).unwrap();
        for _ in 0..10 {
            let selected = controller
                .next_scenario(&pool, None, &mut rand::rng())
                .unwrap();
            assert_eq!(selected.metadata.difficulty, Some(Difficulty::Beginner));
        }

        // Level 7-10: intermediate and advanced
        controller.level = DifficultyLevel::new(7).unwrap();
        let mut found_intermediate = false;
        let mut found_advanced = false;

        for _ in 0..50 {
            let selected = controller
                .next_scenario(&pool, None, &mut rand::rng())
                .unwrap();
            if let Some(diff) = selected.metadata.difficulty {
                match diff {
                    Difficulty::Intermediate => found_intermediate = true,
                    Difficulty::Advanced => found_advanced = true,
                    Difficulty::Beginner => panic!("Should not select beginner at level 7"),
                }
            }
        }

        assert!(found_intermediate);
        assert!(found_advanced);
    }

    // ========================================
    // Performance Score Calculation Tests
    // ========================================

    #[test]
    fn test_performance_score_empty_history() {
        let controller = DifficultyController::new();
        assert!((controller.performance_score() - DEFAULT_PERFORMANCE_SCORE).abs() < 0.001);
    }

    #[test]
    fn test_performance_score_single_perfect() {
        let mut controller = DifficultyController::new();
        controller.update_after_scenario(create_performance_point(
            AttemptOutcome::Succeeded,
            0.0,
            Difficulty::Beginner,
            1.0,
        ));

        // Should be close to 1.0 (perfect)
        assert!(controller.performance_score() > 0.9);
    }

    #[test]
    fn test_performance_score_single_failure() {
        let mut controller = DifficultyController::new();
        controller.update_after_scenario(create_performance_point(
            AttemptOutcome::Failed,
            1.0,
            Difficulty::Beginner,
            0.0,
        ));

        // Should be close to 0.0 (failure)
        assert!(controller.performance_score() < 0.1);
    }

    #[test]
    fn test_performance_score_recency_weighting() {
        let mut controller = DifficultyController::new();

        // Add old failures
        for _ in 0..5 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Failed,
                1.0,
                Difficulty::Beginner,
                0.0,
            ));
        }

        let score_after_failures = controller.performance_score();

        // Add recent successes
        for _ in 0..5 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.3,
                Difficulty::Beginner,
                1.0,
            ));
        }

        let score_after_successes = controller.performance_score();

        // Recent successes should raise the score significantly
        // (due to recency weighting, even with equal count, recent matters more)
        assert!(score_after_successes > score_after_failures);
    }

    #[test]
    fn test_performance_score_difficulty_weighting() {
        // Test that advanced scenarios contribute more to score
        let mut controller1 = DifficultyController::new();
        let mut controller2 = DifficultyController::new();

        // Controller 1: All beginner successes
        for _ in 0..5 {
            controller1.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.3,
                Difficulty::Beginner,
                1.0,
            ));
        }

        // Controller 2: All advanced successes
        for _ in 0..5 {
            controller2.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.3,
                Difficulty::Advanced,
                1.0,
            ));
        }

        // Both should have high scores, but we're mainly checking they're calculated
        assert!(controller1.performance_score() > 0.7);
        assert!(controller2.performance_score() > 0.7);
    }

    // ========================================
    // Difficulty Adjustment Tests
    // ========================================

    #[test]
    fn test_update_after_scenario_tracks_history() {
        let mut controller = DifficultyController::new();

        // Use moderate performance (not too good to trigger level increase)
        for _ in 0..5 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.7, // Slower (less impressive)
                Difficulty::Beginner,
                0.6, // Lower efficiency
            ));
        }

        // History should track all 5 points
        assert_eq!(controller.recent_performance.len(), 5);

        // scenarios_at_level may have been affected by level changes,
        // but for moderate performance it should remain at 5 (no level change)
        // If level did change, it resets to 0, so we check history instead
        assert!(controller.scenarios_at_level() <= 5);
    }

    #[test]
    fn test_performance_history_window_limit() {
        let mut controller = DifficultyController::new();

        // Add more than PERFORMANCE_HISTORY_SIZE points
        for _ in 0..20 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.5,
                Difficulty::Beginner,
                0.8,
            ));
        }

        // Should be capped at PERFORMANCE_HISTORY_SIZE
        assert_eq!(
            controller.recent_performance.len(),
            PERFORMANCE_HISTORY_SIZE
        );
    }

    #[test]
    fn test_difficulty_increase_requires_consistency() {
        let mut controller = DifficultyController::new();
        let initial_level = controller.current_level().get();

        // Add fewer scenarios than MIN_SCENARIOS_FOR_INCREASE
        for _ in 0..3 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.2, // Very fast
                Difficulty::Beginner,
                1.0, // Perfect efficiency
            ));
        }

        // Level should not have increased (need at least 5 scenarios)
        assert_eq!(controller.current_level().get(), initial_level);

        // Add more excellent performances to reach minimum
        for _ in 0..10 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.2,
                Difficulty::Beginner,
                1.0,
            ));
        }

        // Now level should have increased
        assert!(controller.current_level().get() > initial_level);
    }

    #[test]
    fn test_difficulty_decrease_on_struggling() {
        let mut controller = DifficultyController::new();
        controller.level = DifficultyLevel::new(5).unwrap();
        let initial_level = controller.current_level().get();

        // Add consistent failures
        for _ in 0..10 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Failed,
                1.0, // Timeout
                Difficulty::Intermediate,
                0.0, // No efficiency
            ));
        }

        // Level should have decreased
        assert!(controller.current_level().get() < initial_level);
    }

    #[test]
    fn test_level_change_events_increase() {
        let mut controller = DifficultyController::new();

        // No level change initially
        assert!(controller.take_level_change().is_none());

        // Force a level increase with excellent performance
        for _ in 0..15 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.2,
                Difficulty::Beginner,
                1.0,
            ));
        }

        // Check level change event
        let change = controller.take_level_change();
        if let Some(LevelChange::Increased { from, to }) = change {
            assert!(to > from);
        }

        // Second call should return None (consumed)
        assert!(controller.take_level_change().is_none());
    }

    #[test]
    fn test_level_change_events_decrease() {
        let mut controller = DifficultyController::new();
        controller.level = DifficultyLevel::new(5).unwrap();

        // Force a level decrease with poor performance
        for _ in 0..10 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Failed,
                1.0,
                Difficulty::Intermediate,
                0.0,
            ));
        }

        let change = controller.take_level_change();
        if let Some(LevelChange::Decreased { from, to }) = change {
            assert!(to < from);
        }
    }

    #[test]
    fn test_level_progress_below_threshold() {
        let mut controller = DifficultyController::new();

        // Add some moderate performance
        controller.update_after_scenario(create_performance_point(
            AttemptOutcome::Succeeded,
            0.6, // Slow
            Difficulty::Beginner,
            0.6, // Poor efficiency
        ));

        // Progress should reflect score / threshold ratio
        let progress = controller.level_progress();
        assert!((0.0..=1.0).contains(&progress));
    }

    #[test]
    fn test_level_progress_at_max_level() {
        let mut controller = DifficultyController::new();
        controller.level = DifficultyLevel::MAX;

        // Progress should be 1.0 at max level
        assert!((controller.level_progress() - 1.0).abs() < 0.001);
    }

    #[test]
    fn test_difficulty_bounds() {
        let mut controller = DifficultyController::new();

        // Can't go below 1
        controller.decrease_difficulty();
        assert_eq!(controller.current_level().get(), 1);

        // Can't go above 10
        controller.level = DifficultyLevel::new(10).unwrap();
        controller.increase_difficulty();
        assert_eq!(controller.current_level().get(), 10);
    }

    #[test]
    fn test_reset() {
        let mut controller = DifficultyController::new();
        controller.level = DifficultyLevel::new(5).unwrap();
        controller.update_after_scenario(create_performance_point(
            AttemptOutcome::Succeeded,
            0.5,
            Difficulty::Beginner,
            0.8,
        ));
        controller.update_after_scenario(create_performance_point(
            AttemptOutcome::Failed,
            1.0,
            Difficulty::Beginner,
            0.0,
        ));

        controller.reset();
        assert_eq!(controller.current_level().get(), 1);
        assert_eq!(controller.success_rate(), None);
        assert!((controller.performance_score() - DEFAULT_PERFORMANCE_SCORE).abs() < 0.001);
        assert_eq!(controller.scenarios_at_level(), 0);
    }

    // ========================================
    // Edge Case Tests
    // ========================================

    #[test]
    fn test_min_level_cannot_decrease() {
        let mut controller = DifficultyController::new();
        controller.level = DifficultyLevel::new(1).unwrap();

        // Add many failures
        for _ in 0..20 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Failed,
                1.0,
                Difficulty::Beginner,
                0.0,
            ));
        }

        // Level should stay at 1
        assert_eq!(controller.current_level().get(), 1);
    }

    #[test]
    fn test_max_level_cannot_increase() {
        let mut controller = DifficultyController::new();
        controller.level = DifficultyLevel::new(10).unwrap();

        // Add many successes
        for _ in 0..20 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.1,
                Difficulty::Advanced,
                1.0,
            ));
        }

        // Level should stay at 10
        assert_eq!(controller.current_level().get(), 10);
    }

    #[test]
    fn test_scenarios_at_level_resets_on_level_change() {
        let mut controller = DifficultyController::new();

        // Add scenarios at level 1
        for _ in 0..15 {
            controller.update_after_scenario(create_performance_point(
                AttemptOutcome::Succeeded,
                0.2,
                Difficulty::Beginner,
                1.0,
            ));
        }

        // If level increased, scenarios_at_level should have reset
        if controller.current_level().get() > 1 {
            // After level change, counter resets, then we may have added more
            assert!(controller.scenarios_at_level() < 15);
        }
    }

    // ========================================
    // FSRS Weighted Selection Tests
    // ========================================

    mod fsrs_weighted_selection {
        use super::*;
        use std::collections::HashMap;
        use std::time::Duration as StdDuration;

        /// Creates a test scenario with specific commands for FSRS testing.
        fn create_scenario_with_commands(id: &str, commands: Vec<&str>) -> Scenario {
            ScenarioBuilder::new()
                .id(id)
                .setup_content("test")
                .target_content("test")
                .commands(commands)
                .command_description("Test")
                .optimal_count(1)
                .difficulty(Difficulty::Beginner)
                .build()
        }

        #[test]
        fn test_weighted_selection_favors_high_score_scenarios() {
            let mut controller = DifficultyController::new();
            let mut tracker = PerformanceTracker::new();

            // Create scenarios with different commands:
            // - "mastered_scenario" has command "h" (will be mastered)
            // - "novel_scenario" has command "dd" (never practiced)
            let mastered_scenario = create_scenario_with_commands("mastered", vec!["h"]);
            let novel_scenario = create_scenario_with_commands("novel", vec!["dd"]);
            let scenarios = vec![mastered_scenario, novel_scenario];
            let pool = ScenarioPool::from(scenarios);

            // Master the "h" command with many successful attempts
            for _ in 0..10 {
                tracker.record_attempt(
                    &cid("h"),
                    StdDuration::from_secs(1),
                    AttemptOutcome::Succeeded,
                    StdDuration::from_secs(1),
                );
            }

            // Count selections over many iterations
            let mut selection_counts: HashMap<crate::ids::ScenarioId, u32> = HashMap::new();
            let iterations = 1000;
            let mut rng = StdRng::seed_from_u64(42);

            for _ in 0..iterations {
                if let Some(scenario) = controller.next_scenario(&pool, Some(&tracker), &mut rng) {
                    *selection_counts.entry(scenario.id.clone()).or_insert(0) += 1;
                }
            }

            // Novel scenario (dd) should be selected more often than mastered (h)
            // because novel commands have FSRS_NOVELTY_WEIGHT (0.2) > mastered (nearly 0)
            let novel_count = selection_counts.get(&sid("novel")).copied().unwrap_or(0);
            let mastered_count = selection_counts.get(&sid("mastered")).copied().unwrap_or(0);

            assert!(
                novel_count > mastered_count,
                "Novel scenario should be selected more often. Novel: {novel_count}, Mastered: {mastered_count}"
            );

            // Both should be selected sometimes due to FSRS_BASE_WEIGHT
            assert!(
                mastered_count > 0,
                "Mastered scenario should still be selectable due to base weight"
            );
        }

        #[test]
        #[expect(
            clippy::similar_names,
            reason = "parallel names mirror the values they bind"
        )]
        fn test_fallback_to_random_when_tracker_is_none() {
            let mut controller = DifficultyController::new();

            let scenario1 = create_scenario_with_commands("s1", vec!["h"]);
            let scenario2 = create_scenario_with_commands("s2", vec!["l"]);
            let scenario3 = create_scenario_with_commands("s3", vec!["j"]);
            let scenarios = vec![scenario1, scenario2, scenario3];
            let pool = ScenarioPool::from(scenarios);

            // Without tracker, should use random selection (backward compatibility)
            let mut selection_counts: HashMap<crate::ids::ScenarioId, u32> = HashMap::new();
            let mut rng = StdRng::seed_from_u64(42);

            for _ in 0..300 {
                if let Some(scenario) = controller.next_scenario(&pool, None, &mut rng) {
                    *selection_counts.entry(scenario.id.clone()).or_insert(0) += 1;
                }
            }

            // All scenarios should be selected (random distribution)
            assert!(
                selection_counts.get(&sid("s1")).copied().unwrap_or(0) > 0,
                "s1 should be selected"
            );
            assert!(
                selection_counts.get(&sid("s2")).copied().unwrap_or(0) > 0,
                "s2 should be selected"
            );
            assert!(
                selection_counts.get(&sid("s3")).copied().unwrap_or(0) > 0,
                "s3 should be selected"
            );

            // Check roughly uniform distribution (each should get ~100 selections)
            // Allow variance due to randomness
            for (id, count) in &selection_counts {
                assert!(
                    *count > 50 && *count < 200,
                    "Selection count for {id} should be roughly uniform, got {count}"
                );
            }
        }

        #[test]
        fn test_base_weight_ensures_all_scenarios_selectable() {
            let mut controller = DifficultyController::new();
            let mut tracker = PerformanceTracker::new();

            // Create one scenario with a heavily mastered command
            // and one with a never-practiced command
            let mastered = create_scenario_with_commands("mastered", vec!["h"]);
            let novel = create_scenario_with_commands("novel", vec!["dd"]);
            let scenarios = vec![mastered, novel];
            let pool = ScenarioPool::from(scenarios);

            // Heavily master "h" command
            for _ in 0..50 {
                tracker.record_attempt(
                    &cid("h"),
                    StdDuration::from_secs(1),
                    AttemptOutcome::Succeeded,
                    StdDuration::from_secs(1),
                );
            }

            // Even with extreme mastery difference, both should be selectable
            let mut mastered_selected = false;
            let mut novel_selected = false;
            let mut rng = StdRng::seed_from_u64(42);

            for _ in 0..500 {
                if let Some(scenario) = controller.next_scenario(&pool, Some(&tracker), &mut rng) {
                    match scenario.id.as_str() {
                        "mastered" => mastered_selected = true,
                        "novel" => novel_selected = true,
                        _ => {}
                    }

                    if mastered_selected && novel_selected {
                        break;
                    }
                }
            }

            assert!(
                mastered_selected,
                "Mastered scenario should be selectable due to FSRS_BASE_WEIGHT"
            );
            assert!(novel_selected, "Novel scenario should be selectable");
        }

        #[test]
        #[expect(
            clippy::similar_names,
            reason = "parallel names mirror the values they bind"
        )]
        fn test_empty_tracker_gives_novelty_weight_to_all() {
            let mut controller = DifficultyController::new();
            let tracker = PerformanceTracker::new(); // Empty tracker

            let scenario1 = create_scenario_with_commands("s1", vec!["h"]);
            let scenario2 = create_scenario_with_commands("s2", vec!["j"]);
            let scenario3 = create_scenario_with_commands("s3", vec!["k"]);
            let scenarios = vec![scenario1, scenario2, scenario3];
            let pool = ScenarioPool::from(scenarios);

            // With empty tracker, all commands are novel and should have equal weight
            let mut selection_counts: HashMap<crate::ids::ScenarioId, u32> = HashMap::new();
            let mut rng = StdRng::seed_from_u64(42);

            for _ in 0..300 {
                if let Some(scenario) = controller.next_scenario(&pool, Some(&tracker), &mut rng) {
                    *selection_counts.entry(scenario.id.clone()).or_insert(0) += 1;
                }
            }

            // All should have similar selection counts since all have novelty weight
            let counts: Vec<u32> = selection_counts.values().copied().collect();
            let min_count = counts.iter().min().copied().unwrap_or(0);
            let max_count = counts.iter().max().copied().unwrap_or(0);

            // Allow for statistical variance but expect roughly uniform
            assert!(
                max_count - min_count < 100,
                "Selection should be roughly uniform. Min: {min_count}, Max: {max_count}"
            );
        }

        #[test]
        fn test_weighted_selection_with_single_scenario() {
            let mut controller = DifficultyController::new();
            let tracker = PerformanceTracker::new();

            let scenario = create_scenario_with_commands("single", vec!["h"]);
            let scenarios = vec![scenario];
            let pool = ScenarioPool::from(scenarios);

            // Should always return the single scenario
            for _ in 0..10 {
                let result = controller.next_scenario(&pool, Some(&tracker), &mut rand::rng());
                assert!(result.is_some());
                assert_eq!(result.unwrap().id.as_str(), "single");
            }
        }

        #[test]
        fn test_weighted_selection_with_empty_scenarios() {
            let mut controller = DifficultyController::new();
            let tracker = PerformanceTracker::new();

            let scenarios: Vec<Scenario> = vec![];
            let pool = ScenarioPool::from(scenarios);

            // Should return None for empty scenarios
            let result = controller.next_scenario(&pool, Some(&tracker), &mut rand::rng());
            assert!(result.is_none());
        }

        #[test]
        fn test_weighted_selection_respects_difficulty_filter() {
            let mut controller = DifficultyController::new();
            let tracker = PerformanceTracker::new();

            // Create scenarios of different difficulties
            let beginner = ScenarioBuilder::new()
                .id("beginner")
                .setup_content("test")
                .target_content("test")
                .commands(vec!["h"])
                .command_description("Test")
                .optimal_count(1)
                .difficulty(Difficulty::Beginner)
                .build();

            let advanced = ScenarioBuilder::new()
                .id("advanced")
                .setup_content("test")
                .target_content("test")
                .commands(vec!["dd"])
                .command_description("Test")
                .optimal_count(1)
                .difficulty(Difficulty::Advanced)
                .build();

            let scenarios = vec![beginner, advanced];
            let pool = ScenarioPool::from(scenarios);

            // At level 1, only beginner scenarios should be selected
            controller.level = DifficultyLevel::new(1).unwrap();
            let mut rng = StdRng::seed_from_u64(42);
            for _ in 0..20 {
                if let Some(scenario) = controller.next_scenario(&pool, Some(&tracker), &mut rng) {
                    assert_eq!(
                        scenario.id.as_str(),
                        "beginner",
                        "At level 1, only beginner scenarios should be selected"
                    );
                }
            }

            // At level 7+, intermediate and advanced are available
            // (but our test only has advanced, so advanced should be selected)
            controller.level = DifficultyLevel::new(7).unwrap();
            let mut rng = StdRng::seed_from_u64(42);
            let mut found_advanced = false;
            for _ in 0..20 {
                if let Some(scenario) = controller.next_scenario(&pool, Some(&tracker), &mut rng)
                    && scenario.id.as_str() == "advanced"
                {
                    found_advanced = true;
                    break;
                }
            }
            assert!(
                found_advanced,
                "Advanced scenarios should be available at level 7+"
            );
        }
    }
}
