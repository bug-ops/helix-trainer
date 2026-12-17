//! Memory profiling with DHAT for scenario mastery system
//!
//! Run with:
//!   cargo run --release --example `memory_profile`
//!
//! View results:
//!   Open dhat-heap.json at <https://nnethercote.github.io/dh_view/dh_view.html>

#![expect(
    clippy::cast_possible_truncation,
    reason = "the example replicates the production XP float-to-integer formula verbatim"
)]

use helix_trainer::time::{Timestamp, Zone};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum ScenarioMastery {
    Learning,
    Proficient,
    Mastered,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ScenarioCompletion {
    scenario_id: String,
    attempts: u32,
    best_score: u32,
    perfect_count: u32,
    total_xp_earned: u64,
    first_attempt: Timestamp,
    last_attempt: Timestamp,
    mastery_level: ScenarioMastery,
    attempts_today: u32,
    last_attempt_date: String,
}

impl ScenarioCompletion {
    fn new(scenario_id: String) -> Self {
        let now = Timestamp::now();
        Self {
            scenario_id,
            attempts: 0,
            best_score: 0,
            perfect_count: 0,
            total_xp_earned: 0,
            first_attempt: now,
            last_attempt: now,
            mastery_level: ScenarioMastery::Learning,
            attempts_today: 0,
            last_attempt_date: Zone::UTC.day_of(now).to_string(),
        }
    }

    fn record_completion(&mut self, score: u32, xp_earned: u64) {
        let now = Timestamp::now();
        let today = Zone::UTC.day_of(now).to_string();

        if today != self.last_attempt_date {
            self.attempts_today = 0;
            self.last_attempt_date = today;
        }

        self.attempts += 1;
        self.attempts_today += 1;
        self.best_score = self.best_score.max(score);
        if score == 100 {
            self.perfect_count += 1;
        }
        self.total_xp_earned += xp_earned;
        self.last_attempt = now;

        self.update_mastery();
    }

    fn update_mastery(&mut self) {
        self.mastery_level = if self.perfect_count >= 2 {
            ScenarioMastery::Mastered
        } else if self.attempts >= 3 && self.best_score >= 90 {
            ScenarioMastery::Proficient
        } else {
            ScenarioMastery::Learning
        };
    }

    fn xp_multiplier(&self) -> f64 {
        let mastery_mult = match self.mastery_level {
            ScenarioMastery::Learning => 1.0,
            ScenarioMastery::Proficient => 0.5,
            ScenarioMastery::Mastered => 0.2,
        };

        let session_mult = match self.attempts_today {
            0 => 1.0,
            1..=2 => 0.7,
            _ => 0.3,
        };

        mastery_mult * session_mult
    }
}

struct ScenarioHistoryTracker {
    completions: HashMap<String, ScenarioCompletion>,
}

impl Default for ScenarioHistoryTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl ScenarioHistoryTracker {
    fn new() -> Self {
        Self {
            completions: HashMap::new(),
        }
    }

    fn get_or_create(&mut self, scenario_id: &str) -> &mut ScenarioCompletion {
        self.completions
            .entry(scenario_id.to_string())
            .or_insert_with(|| ScenarioCompletion::new(scenario_id.to_string()))
    }

    fn get_xp_multiplier(&self, scenario_id: &str) -> f64 {
        self.completions
            .get(scenario_id)
            .map_or(1.0, ScenarioCompletion::xp_multiplier)
    }

    #[expect(
        clippy::cast_sign_loss,
        reason = "a float-to-int `as` saturates, so a negative value maps to 0"
    )]
    #[expect(
        clippy::cast_precision_loss,
        reason = "integer counters and scores stay far below 2^52, so the f64 value is exact"
    )]
    fn record_completion(&mut self, scenario_id: &str, score: u32, base_xp: u64) -> u64 {
        let multiplier = self.get_xp_multiplier(scenario_id);
        let actual_xp = (base_xp as f64 * multiplier) as u64;

        let completion = self.get_or_create(scenario_id);
        completion.record_completion(score, actual_xp);

        actual_xp
    }

    #[expect(
        clippy::unwrap_used,
        reason = "developer tool over constant inputs; a broken one must abort the run"
    )]
    fn to_json(&self) -> String {
        serde_json::to_string(&self.completions).unwrap()
    }
}

fn main() {
    let _profiler = dhat::Profiler::new_heap();

    println!("Memory Profiling: Scenario Mastery XP Scaling");
    println!("==============================================\n");

    // Test 1: Small scenario set (typical user - 50 scenarios)
    println!("Test 1: Small scenario set (50 scenarios)");
    {
        let mut tracker = ScenarioHistoryTracker::new();
        for i in 0..50 {
            let scenario_id = format!("scenario_{i:03}");
            // Simulate 3 attempts per scenario
            tracker.record_completion(&scenario_id, 80, 50);
            tracker.record_completion(&scenario_id, 95, 50);
            tracker.record_completion(&scenario_id, 100, 50);
        }
        let json = tracker.to_json();
        println!("  JSON size: {} bytes", json.len());
    }

    // Test 2: Medium scenario set (active user - 200 scenarios)
    println!("\nTest 2: Medium scenario set (200 scenarios)");
    {
        let mut tracker = ScenarioHistoryTracker::new();
        for i in 0..200 {
            let scenario_id = format!("scenario_{i:03}");
            tracker.record_completion(&scenario_id, 80, 50);
            tracker.record_completion(&scenario_id, 95, 50);
            tracker.record_completion(&scenario_id, 100, 50);
        }
        let json = tracker.to_json();
        println!("  JSON size: {} bytes", json.len());
    }

    // Test 3: Large scenario set (worst case - 1000 scenarios)
    println!("\nTest 3: Large scenario set (1000 scenarios)");
    {
        let mut tracker = ScenarioHistoryTracker::new();
        for i in 0..1000 {
            let scenario_id = format!("scenario_{i:03}");
            tracker.record_completion(&scenario_id, 80, 50);
            tracker.record_completion(&scenario_id, 95, 50);
            tracker.record_completion(&scenario_id, 100, 50);
        }
        let json = tracker.to_json();
        println!("  JSON size: {} bytes", json.len());
    }

    // Test 4: Repeated attempts (spam detection)
    println!("\nTest 4: Repeated attempts (10 scenarios, 100 attempts each)");
    {
        let mut tracker = ScenarioHistoryTracker::new();
        for i in 0..10 {
            let scenario_id = format!("scenario_{i:03}");
            for _ in 0..100 {
                tracker.record_completion(&scenario_id, 100, 50);
            }
        }
        let json = tracker.to_json();
        println!("  JSON size: {} bytes", json.len());
    }

    // Test 5: HashMap growth pattern
    println!("\nTest 5: HashMap growth (0 -> 10000 scenarios)");
    {
        let mut tracker = ScenarioHistoryTracker::new();
        for i in 0..10000 {
            let scenario_id = format!("scenario_{i:05}");
            tracker.record_completion(&scenario_id, 100, 50);
        }
        let json = tracker.to_json();
        println!("  JSON size: {} bytes", json.len());
    }

    println!("\nProfiling complete. Results saved to dhat-heap.json");
    println!("View at: https://nnethercote.github.io/dh_view/dh_view.html");
}
