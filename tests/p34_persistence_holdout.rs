//! Holdout for the P3-P4 batch, stable profile bytes (#669).

use helix_trainer::gamification::UserProfile;
use serde_json::json;

#[test]
fn test_669_completed_difficulties_and_history_serialize_in_one_order() {
    let mut source = serde_json::to_value(UserProfile::new()).expect("serialize");
    source["difficulties_completed"] = json!(["beginner", "intermediate", "advanced"]);
    let record = |id: &str| {
        json!({
            "scenario_id": id,
            "attempts": 1,
            "best_score": 50,
            "perfect_count": 0,
            "total_xp_earned": 1,
            "first_attempt": "2026-01-10T10:00:00Z",
            "last_attempt": "2026-01-10T10:00:00Z",
            "mastery_level": "Learning",
            "attempts_today": 1,
            "last_attempt_date": "2026-01-10"
        })
    };
    let completions: serde_json::Map<String, serde_json::Value> =
        ["a_001", "b_001", "c_001", "d_001", "e_001", "f_001"]
            .into_iter()
            .map(|id| (id.to_string(), record(id)))
            .collect();
    source["scenario_history"] = json!({ "completions": completions });
    let source = source.to_string();
    let reserialize = || {
        let profile: UserProfile = serde_json::from_str(&source).expect("deserialize");
        serde_json::to_string(&profile).expect("serialize")
    };

    let first = reserialize();

    for _ in 0..8 {
        assert_eq!(reserialize(), first);
    }
}
