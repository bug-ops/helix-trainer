//! Tests for `ScenarioCollection`

use super::*;
use crate::config::{ScenarioMetadata, ScoringConfig, Setup, Solution, TargetState};
use crate::testing::{ncmd, sid};
use crate::time::Timestamp;

#[test]
fn criterion_never_accepts_nothing_and_any_accepts_everything() {
    let beginners = Criterion::one_of(Difficulty::Beginner, []);

    assert!(beginners.admits(Some(&Difficulty::Beginner)));
    assert!(!beginners.admits(Some(&Difficulty::Advanced)));
    assert!(!beginners.admits(None));
    assert!(Criterion::<Difficulty>::Any.admits(None));
    assert!(NonEmptySet::<u8>::try_from(HashSet::new()).is_err());
}

#[test]
fn criterion_toggle_helpers_keep_the_set_non_empty() {
    let set = NonEmptySet::new(1u8, [2]);

    let smaller = set.without(&1).expect("one value remains");

    assert!(smaller.contains(&2));
    assert!(smaller.without(&2).is_none());
}

#[test]
fn prerequisite_filter_selects_by_presence_of_prerequisites() {
    let mut with = create_scenario("with_prereq", "With", None, None, vec![]);
    with.metadata.prerequisites = vec![sid("other")];
    let without = create_scenario("no_prereq", "Without", None, None, vec![]);
    let mut collection = ScenarioCollection::new(vec![with, without]);

    collection.apply_filter(
        &ScenarioFilter {
            prerequisites: PrerequisiteFilter::WithPrerequisites,
            ..Default::default()
        },
        None,
    );
    assert_eq!(collection.count(), 1);

    collection.apply_filter(
        &ScenarioFilter {
            prerequisites: PrerequisiteFilter::WithoutPrerequisites,
            ..Default::default()
        },
        None,
    );
    assert_eq!(collection.count(), 1);
}

/// Helper to create a test scenario with metadata
#[expect(
    clippy::needless_pass_by_value,
    reason = "call sites pass `vec![..]` literals by value"
)]
fn create_scenario(
    id: &str,
    name: &str,
    category: Option<ScenarioCategory>,
    difficulty: Option<Difficulty>,
    commands: Vec<&str>,
) -> Scenario {
    Scenario {
        id: sid(id),
        name: name.to_string(),
        description: "Test scenario".to_string(),
        setup: Setup {
            file_content: "test".to_string(),
            language: None,
            cursor: crate::testing::point(0, 0),
        },
        target: TargetState {
            file_content: "test".to_string(),
            cursor: crate::testing::point(0, 0),
        },
        solution: Solution {
            commands: vec!["test".to_string()],
            description: "Test solution".to_string(),
        },
        hints: vec![],
        scoring: ScoringConfig {
            optimal_count: std::num::NonZeroUsize::new(1).unwrap(),
            max_points: 100,
            tolerance: 0,
        },
        metadata: ScenarioMetadata {
            category,
            difficulty,
            tags: vec![],
            commands_taught: commands.iter().map(|s| ncmd(s)).collect(),
            prerequisites: vec![],
            ..Default::default()
        },
    }
}

#[test]
fn test_collection_creation() {
    let scenarios = vec![
        create_scenario(
            "001",
            "First",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Second",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Intermediate),
            vec!["d"],
        ),
    ];

    let collection = ScenarioCollection::new(scenarios);

    assert_eq!(collection.total_count(), 2);
    assert_eq!(collection.count(), 2); // No filter applied yet
}

#[test]
fn test_filter_by_category() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Movement1",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Editing1",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d"],
        ),
        create_scenario(
            "003",
            "Movement2",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Intermediate),
            vec!["w"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);

    let filter = ScenarioFilter {
        categories: Criterion::one_of(ScenarioCategory::Movement, []),
        ..Default::default()
    };

    collection.apply_filter(&filter, None);

    assert_eq!(collection.count(), 2); // Only Movement scenarios
    let filtered = collection.filtered();
    assert_eq!(filtered[0].name, "Movement1");
    assert_eq!(filtered[1].name, "Movement2");
}

#[test]
fn test_filter_by_difficulty() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Easy1",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Hard1",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Advanced),
            vec!["d"],
        ),
        create_scenario(
            "003",
            "Easy2",
            Some(ScenarioCategory::Clipboard),
            Some(Difficulty::Beginner),
            vec!["y"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);

    let filter = ScenarioFilter {
        difficulties: Criterion::one_of(Difficulty::Beginner, []),
        ..Default::default()
    };

    collection.apply_filter(&filter, None);

    assert_eq!(collection.count(), 2); // Only Beginner scenarios
}

#[test]
fn test_filter_by_command() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Delete",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d", "x"],
        ),
        create_scenario(
            "002",
            "Movement",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h", "j"],
        ),
        create_scenario(
            "003",
            "Mixed",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Intermediate),
            vec!["d", "w"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);

    let filter = ScenarioFilter {
        commands: Criterion::one_of(ncmd("d"), []),
        ..Default::default()
    };

    collection.apply_filter(&filter, None);

    assert_eq!(collection.count(), 2); // Scenarios teaching 'd' command
    let filtered = collection.filtered();
    assert_eq!(filtered[0].name, "Delete");
    assert_eq!(filtered[1].name, "Mixed");
}

#[test]
fn test_filter_multiple_criteria() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Easy Movement",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Hard Movement",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Advanced),
            vec!["w"],
        ),
        create_scenario(
            "003",
            "Easy Editing",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);

    let filter = ScenarioFilter {
        categories: Criterion::one_of(ScenarioCategory::Movement, []),
        difficulties: Criterion::one_of(Difficulty::Beginner, []),
        ..Default::default()
    };

    collection.apply_filter(&filter, None);

    assert_eq!(collection.count(), 1); // Only beginner movement
    assert_eq!(collection.filtered()[0].name, "Easy Movement");
}

#[test]
fn test_filter_by_completion_status() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Completed1",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "NotCompleted1",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d"],
        ),
        create_scenario(
            "003",
            "Completed2",
            Some(ScenarioCategory::Clipboard),
            Some(Difficulty::Beginner),
            vec!["y"],
        ),
    ];

    let mut profile = UserProfile::new();
    profile.scenario_history_mut().record_completion(
        &sid("001"),
        100,
        crate::learning::CompletionQuality::Perfect,
        50,
        crate::testing::moment(Timestamp::now()),
    );
    profile.scenario_history_mut().record_completion(
        &sid("003"),
        100,
        crate::learning::CompletionQuality::Perfect,
        50,
        crate::testing::moment(Timestamp::now()),
    );

    let mut collection = ScenarioCollection::new(scenarios);

    let completed_filter = ScenarioFilter {
        completion: CompletionFilter::CompletedOnly,
        ..Default::default()
    };
    collection.apply_filter(&completed_filter, Some(&profile));
    let completed_names: Vec<&str> = collection
        .filtered()
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(completed_names, vec!["Completed1", "Completed2"]);

    let not_completed_filter = ScenarioFilter {
        completion: CompletionFilter::NotCompletedOnly,
        ..Default::default()
    };
    collection.apply_filter(&not_completed_filter, Some(&profile));
    let not_completed_names: Vec<&str> = collection
        .filtered()
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(not_completed_names, vec!["NotCompleted1"]);
}

#[test]
fn test_sort_by_name() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Zebra",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Apple",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d"],
        ),
        create_scenario(
            "003",
            "Middle",
            Some(ScenarioCategory::Clipboard),
            Some(Difficulty::Beginner),
            vec!["y"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);
    collection.sort(SortMode::ByName, None);

    let sorted = collection.filtered();
    assert_eq!(sorted[0].name, "Apple");
    assert_eq!(sorted[1].name, "Middle");
    assert_eq!(sorted[2].name, "Zebra");
}

#[test]
fn test_sort_by_difficulty() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Advanced",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Advanced),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Beginner",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d"],
        ),
        create_scenario(
            "003",
            "Intermediate",
            Some(ScenarioCategory::Clipboard),
            Some(Difficulty::Intermediate),
            vec!["y"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);
    collection.sort(SortMode::ByDifficulty, None);

    let sorted = collection.filtered();
    assert_eq!(sorted[0].name, "Beginner");
    assert_eq!(sorted[1].name, "Intermediate");
    assert_eq!(sorted[2].name, "Advanced");
}

#[test]
fn test_sort_by_category() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Clipboard",
            Some(ScenarioCategory::Clipboard),
            Some(Difficulty::Beginner),
            vec!["y"],
        ),
        create_scenario(
            "002",
            "Movement",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "003",
            "Editing",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);
    collection.sort(SortMode::ByCategory, None);

    let sorted = collection.filtered();
    // Categories are sorted by enum order
    assert_eq!(sorted[0].name, "Movement");
    assert_eq!(sorted[1].name, "Editing");
    assert_eq!(sorted[2].name, "Clipboard");
}

#[test]
fn test_sort_by_category_then_difficulty() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Movement Advanced",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Advanced),
            vec!["w"],
        ),
        create_scenario(
            "002",
            "Editing Beginner",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["x"],
        ),
        create_scenario(
            "003",
            "Movement Beginner",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "004",
            "Editing Advanced",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Advanced),
            vec!["c"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);
    collection.sort(SortMode::ByCategoryThenDifficulty, None);

    let sorted = collection.filtered();
    // Should group by category, then sort by difficulty within each group
    assert_eq!(sorted[0].name, "Movement Beginner");
    assert_eq!(sorted[1].name, "Movement Advanced");
    assert_eq!(sorted[2].name, "Editing Beginner");
    assert_eq!(sorted[3].name, "Editing Advanced");
}

#[test]
fn test_sort_by_difficulty_then_category() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Movement Advanced",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Advanced),
            vec!["w"],
        ),
        create_scenario(
            "002",
            "Editing Beginner",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["x"],
        ),
        create_scenario(
            "003",
            "Movement Beginner",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "004",
            "Editing Advanced",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Advanced),
            vec!["c"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);
    collection.sort(SortMode::ByDifficultyThenCategory, None);

    let sorted = collection.filtered();
    // Should sort by difficulty first, then by category within each difficulty level
    // Beginner: Movement, Editing (category order)
    // Advanced: Movement, Editing (category order)
    assert_eq!(sorted[0].name, "Movement Beginner");
    assert_eq!(sorted[1].name, "Editing Beginner");
    assert_eq!(sorted[2].name, "Movement Advanced");
    assert_eq!(sorted[3].name, "Editing Advanced");
}

#[test]
fn test_reset_filter() {
    let scenarios = vec![
        create_scenario(
            "001",
            "First",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Second",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Intermediate),
            vec!["d"],
        ),
    ];

    let mut collection = ScenarioCollection::new(scenarios);

    // Apply filter
    let filter = ScenarioFilter {
        categories: Criterion::one_of(ScenarioCategory::Movement, []),
        ..Default::default()
    };
    collection.apply_filter(&filter, None);
    assert_eq!(collection.count(), 1);

    // Reset filter
    collection.reset_filter();
    assert_eq!(collection.count(), 2); // Back to all scenarios
}

#[test]
fn test_get_categories() {
    let scenarios = vec![
        create_scenario(
            "001",
            "First",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Second",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d"],
        ),
        create_scenario(
            "003",
            "Third",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["w"],
        ),
    ];

    let collection = ScenarioCollection::new(scenarios);
    let categories = collection.categories();

    assert_eq!(categories.len(), 2); // Movement and Editing
    assert!(categories.contains(&ScenarioCategory::Movement));
    assert!(categories.contains(&ScenarioCategory::Editing));
}

#[test]
fn test_get_difficulties() {
    let scenarios = vec![
        create_scenario(
            "001",
            "Easy",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Medium",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Intermediate),
            vec!["d"],
        ),
        create_scenario(
            "003",
            "Hard",
            Some(ScenarioCategory::Clipboard),
            Some(Difficulty::Advanced),
            vec!["y"],
        ),
    ];

    let collection = ScenarioCollection::new(scenarios);
    let difficulties = collection.difficulties();

    assert_eq!(difficulties.len(), 3);
    assert_eq!(difficulties[0], Difficulty::Beginner);
    assert_eq!(difficulties[1], Difficulty::Intermediate);
    assert_eq!(difficulties[2], Difficulty::Advanced);
}

#[test]
fn test_get_filtered_by_index() {
    let scenarios = vec![
        create_scenario(
            "001",
            "First",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
        create_scenario(
            "002",
            "Second",
            Some(ScenarioCategory::Editing),
            Some(Difficulty::Beginner),
            vec!["d"],
        ),
    ];

    let collection = ScenarioCollection::new(scenarios);

    assert_eq!(collection.get_filtered_by_index(0).unwrap().name, "First");
    assert_eq!(collection.get_filtered_by_index(1).unwrap().name, "Second");
    assert!(collection.get_filtered_by_index(2).is_none());
}

#[test]
fn test_filter_empty_result() {
    let scenarios = vec![create_scenario(
        "001",
        "Movement",
        Some(ScenarioCategory::Movement),
        Some(Difficulty::Beginner),
        vec!["h"],
    )];

    let mut collection = ScenarioCollection::new(scenarios);

    let filter = ScenarioFilter {
        categories: Criterion::one_of(ScenarioCategory::Editing, []),
        ..Default::default()
    };

    collection.apply_filter(&filter, None);

    assert_eq!(collection.count(), 0); // No matching scenarios
    assert!(collection.filtered().is_empty());
}

#[test]
fn test_scenarios_without_metadata() {
    // Scenario without metadata
    let scenario_no_meta = Scenario {
        id: sid("no_meta"),
        name: "No Metadata".to_string(),
        description: "Test".to_string(),
        setup: Setup {
            file_content: "test".to_string(),
            language: None,
            cursor: crate::testing::point(0, 0),
        },
        target: TargetState {
            file_content: "test".to_string(),
            cursor: crate::testing::point(0, 0),
        },
        solution: Solution {
            commands: vec!["test".to_string()],
            description: "Test".to_string(),
        },
        hints: vec![],
        scoring: ScoringConfig {
            optimal_count: std::num::NonZeroUsize::new(1).unwrap(),
            max_points: 100,
            tolerance: 0,
        },
        metadata: ScenarioMetadata::default(),
    };

    let scenarios = vec![
        scenario_no_meta,
        create_scenario(
            "001",
            "With Metadata",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        ),
    ];

    let collection = ScenarioCollection::new(scenarios);

    // Filtering by category should exclude scenario without metadata
    let filter = ScenarioFilter {
        categories: Criterion::one_of(ScenarioCategory::Movement, []),
        ..Default::default()
    };

    let mut filtered_collection = collection;
    filtered_collection.apply_filter(&filter, None);

    assert_eq!(filtered_collection.count(), 1);
    assert_eq!(filtered_collection.filtered()[0].name, "With Metadata");
}

#[test]
fn test_active_filter_and_sort() {
    let scenarios = vec![create_scenario(
        "001",
        "First",
        Some(ScenarioCategory::Movement),
        Some(Difficulty::Beginner),
        vec!["h"],
    )];

    let mut collection = ScenarioCollection::new(scenarios);

    // Check initial state (default is ByDifficultyThenCategory)
    assert_eq!(collection.active_sort(), SortMode::ByDifficultyThenCategory);

    // Apply filter and sort
    let filter = ScenarioFilter {
        categories: Criterion::one_of(ScenarioCategory::Movement, []),
        ..Default::default()
    };
    collection.apply_filter(&filter, None);
    collection.sort(SortMode::ByName, None);

    // Check active filter and sort are tracked
    assert!(collection.active_filter().categories.is_restricted());
    assert_eq!(collection.active_sort(), SortMode::ByName);
}

mod stale_index_tests {
    use super::*;

    const ALL_SORT_MODES: [SortMode; 7] = [
        SortMode::ByName,
        SortMode::ByDifficulty,
        SortMode::ByCategory,
        SortMode::ByProgress,
        SortMode::ByCategoryThenDifficulty,
        SortMode::ByDifficultyThenCategory,
        SortMode::ByMastery,
    ];

    fn collection_with_stale_index() -> ScenarioCollection {
        let mut collection = ScenarioCollection::new(vec![
            create_scenario("001", "B", None, None, vec!["h"]),
            create_scenario("002", "A", None, None, vec!["d"]),
        ]);
        collection.filtered_indices.push(99);
        collection
    }

    #[test]
    fn sorting_with_an_out_of_range_index_never_panics() {
        let profile = UserProfile::new();
        for mode in ALL_SORT_MODES {
            let mut collection = collection_with_stale_index();
            collection.sort(mode, Some(&profile));
            collection.sort(mode, None);
            assert_eq!(collection.filtered().len(), 2, "{mode:?}");
        }
    }

    #[test]
    fn lookups_skip_an_out_of_range_index() {
        let mut collection = collection_with_stale_index();
        collection.sort(SortMode::ByName, None);

        assert_eq!(collection.filtered().len(), 2);
        let resolved: Vec<_> = (0..collection.count())
            .filter_map(|i| collection.get_filtered_by_index(i))
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(resolved, ["A", "B"]);
        assert_eq!(collection.count(), 3);
    }
}

mod curriculum_stats_tests {
    use super::*;

    fn three_scenario_collection() -> ScenarioCollection {
        ScenarioCollection::new(vec![
            create_scenario(
                "001",
                "First",
                Some(ScenarioCategory::Movement),
                Some(Difficulty::Beginner),
                vec!["h"],
            ),
            create_scenario(
                "002",
                "Second",
                Some(ScenarioCategory::Editing),
                Some(Difficulty::Beginner),
                vec!["d"],
            ),
            create_scenario(
                "003",
                "Third",
                Some(ScenarioCategory::Movement),
                Some(Difficulty::Beginner),
                vec!["l"],
            ),
        ])
    }

    /// Regression guard for S1: a scenario completed multiple times, only
    /// perfect on some of those runs, must contribute exactly 1 to `completed`
    /// and `perfected` - never derived from the replay-inclusive event
    /// counters (`profile.scenarios_completed()`/`perfect_scenarios`).
    #[test]
    fn test_curriculum_stats_replay_heavy_scenario_counts_once() {
        let collection = three_scenario_collection();
        let mut profile = UserProfile::new();
        // Three attempts on "001": two perfect, one not.
        profile.scenario_history_mut().record_completion(
            &sid("001"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );
        profile.scenario_history_mut().record_completion(
            &sid("001"),
            80,
            crate::learning::CompletionQuality::Imperfect,
            40,
            crate::testing::moment(Timestamp::now()),
        );
        profile.scenario_history_mut().record_completion(
            &sid("001"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );

        let stats = collection.curriculum_stats(&profile);

        assert_eq!(stats.total, 3);
        assert_eq!(stats.completed, 1);
        assert_eq!(stats.perfected, 1);
    }

    #[test]
    fn test_curriculum_stats_per_category_sorted_by_enum_order() {
        // Insertion order is deliberately the reverse of enum order (Editing
        // before Movement) - if `curriculum_stats` ever dropped the explicit
        // `sort_by_key`, this fixture would catch it by returning
        // first-seen order instead. `three_scenario_collection` (Movement,
        // Editing, Movement) would NOT catch that regression, since its
        // insertion order already happens to match enum order.
        let scenarios = vec![
            create_scenario(
                "001",
                "First",
                Some(ScenarioCategory::Editing),
                Some(Difficulty::Beginner),
                vec!["d"],
            ),
            create_scenario(
                "002",
                "Second",
                Some(ScenarioCategory::Movement),
                Some(Difficulty::Beginner),
                vec!["h"],
            ),
        ];
        let collection = ScenarioCollection::new(scenarios);
        let mut profile = UserProfile::new();
        profile.scenario_history_mut().record_completion(
            &sid("001"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );
        profile.scenario_history_mut().record_completion(
            &sid("002"),
            50,
            crate::learning::CompletionQuality::Imperfect,
            25,
            crate::testing::moment(Timestamp::now()),
        );

        let stats = collection.curriculum_stats(&profile);

        // Movement (0) sorts before Editing (1) per ScenarioCategory enum order,
        // despite Editing having been inserted first.
        assert_eq!(
            stats.per_category,
            vec![
                (ScenarioCategory::Movement, 0, 1), // 002 completed but not perfect
                (ScenarioCategory::Editing, 1, 1),  // 001 perfect
            ]
        );
    }

    #[test]
    fn test_curriculum_stats_uncategorized_excluded_from_breakdown_but_counted_in_total() {
        let mut scenarios = vec![create_scenario(
            "001",
            "First",
            Some(ScenarioCategory::Movement),
            Some(Difficulty::Beginner),
            vec!["h"],
        )];
        scenarios.push(create_scenario(
            "004",
            "Uncategorized",
            None,
            Some(Difficulty::Beginner),
            vec!["x"],
        ));
        let collection = ScenarioCollection::new(scenarios);

        let profile = UserProfile::new();
        let stats = collection.curriculum_stats(&profile);

        assert_eq!(stats.total, 2);
        let category_total: usize = stats.per_category.iter().map(|(_, _, total)| total).sum();
        assert_eq!(
            category_total, 1,
            "uncategorized scenario must not appear in per_category"
        );
    }

    #[test]
    fn test_completed_count_matches_curriculum_stats_completed() {
        let collection = three_scenario_collection();
        let mut profile = UserProfile::new();
        profile.scenario_history_mut().record_completion(
            &sid("001"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );

        assert_eq!(
            collection.completed_count(&profile),
            collection.curriculum_stats(&profile).completed
        );
    }

    #[test]
    fn test_is_curriculum_complete_empty_collection_is_false() {
        let collection = ScenarioCollection::new(vec![]);
        let profile = UserProfile::new();
        assert!(!collection.is_curriculum_complete(&profile));
    }

    #[test]
    fn test_is_curriculum_complete_all_but_one_is_false() {
        let collection = three_scenario_collection();
        let mut profile = UserProfile::new();
        profile.scenario_history_mut().record_completion(
            &sid("001"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );
        profile.scenario_history_mut().record_completion(
            &sid("002"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );

        assert!(!collection.is_curriculum_complete(&profile));
    }

    #[test]
    fn test_is_curriculum_complete_all_completed_is_true() {
        let collection = three_scenario_collection();
        let mut profile = UserProfile::new();
        profile.scenario_history_mut().record_completion(
            &sid("001"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );
        profile.scenario_history_mut().record_completion(
            &sid("002"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );
        profile.scenario_history_mut().record_completion(
            &sid("003"),
            100,
            crate::learning::CompletionQuality::Perfect,
            50,
            crate::testing::moment(Timestamp::now()),
        );

        assert!(collection.is_curriculum_complete(&profile));
    }
}
