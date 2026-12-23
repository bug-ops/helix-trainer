//! P2-P4 batch, view follows the panel and is drawn (#629, #784, #785, #799).

#[path = "b788/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod b788;
#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use b788::{
    Panel, Screen, completed, editor, editor_at, load_toml, numbered, press, resize, scenario_toml,
};
use common::{app, bundled, clock, content, start_first};
use helix_trainer::config::{Scenario, ScenarioLoader};
use helix_trainer::gamification::UserProfile;
use helix_trainer::input::keymap::CanonicalKeys;
use helix_trainer::ui::AppState;

fn play_sized(scenario: Scenario, cols: u16, rows: u16) -> AppState {
    let mut state = app(vec![scenario], UserProfile::new(), clock());
    resize(&mut state, cols, rows);
    start_first(&mut state);
    state
}

fn marked_line(state: &AppState) -> String {
    content(state)
        .lines()
        .find(|line| line.contains('@'))
        .expect("marker typed")
        .to_string()
}

#[test]
fn test_629_half_page_follows_the_panel_at_80x24() {
    let mut state = editor(&numbered(100), None);
    resize(&mut state, 80, 24);

    press(&mut state, "<C-d>i@<Esc>");

    assert_eq!(marked_line(&state), "@line 004");
}

#[test]
fn test_629_full_page_follows_the_panel_at_80x24() {
    let mut state = editor(&numbered(100), None);
    resize(&mut state, 80, 24);

    press(&mut state, "<C-f>i@<Esc>");

    assert_eq!(marked_line(&state), "@line 011");
}

/// A terminal tall enough for more than 13 inner rows, so `zt`, `zz` and `zb` differ.
#[test]
fn test_784_view_commands_move_the_drawn_window() {
    let mut state = editor_at(&numbered(100), (49, 0), None);
    resize(&mut state, 80, 40);
    let mut offsets = Vec::new();
    let mut height = 0;

    for command in ["zt", "zz", "zb"] {
        press(&mut state, command);
        let shown = Screen::draw(&state, 80, 40).lines(Panel::Current);
        height = shown.len();
        offsets.push(
            shown
                .iter()
                .position(|&n| n == 50)
                .expect("cursor line is drawn"),
        );
    }

    assert!(height >= 13, "panel has {height} rows");
    assert_eq!(offsets, [5, (height - 1) / 2, height - 6]);
}

#[test]
fn test_784_zj_scrolls_the_drawn_window() {
    let mut state = editor_at(&numbered(100), (49, 0), None);
    resize(&mut state, 80, 40);
    press(&mut state, "zz");
    let before = Screen::draw(&state, 80, 40).lines(Panel::Current);

    press(&mut state, "zj");
    let after = Screen::draw(&state, 80, 40).lines(Panel::Current);

    assert_eq!(after.first(), before.first().map(|n| n + 1).as_ref());
}

#[test]
fn test_785_pinned_view_draws_a_moving_window_on_a_small_panel() {
    let toml = scenario_toml(
        &numbered(100),
        (49, 0),
        (0, 0),
        "\"zt\"",
        "[scenarios.metadata.view]\nrows = 24",
    );
    let mut state = play_sized(load_toml(&toml).expect("pinned view loads"), 80, 24);
    let mut offsets = Vec::new();

    for command in ["zt", "zz", "zb"] {
        press(&mut state, command);
        let shown = Screen::draw(&state, 80, 24).lines(Panel::Current);
        assert_eq!(shown.len(), 7);
        offsets.push(
            shown
                .iter()
                .position(|&n| n == 50)
                .expect("cursor line is drawn"),
        );
    }

    assert_eq!(offsets, [2, 3, 5]);
}

fn teaching(command: &str) -> Vec<Scenario> {
    ScenarioLoader::new()
        .load_from_embedded("en")
        .expect("bundled scenarios load")
        .into_iter()
        .filter(|s| {
            s.metadata
                .commands_taught
                .iter()
                .any(|c| c.as_str() == command)
        })
        .collect()
}

/// Physical keys of the solution notation: prompts and `:` lines end with `Enter`.
fn type_solution(state: &mut AppState, commands: &[String]) {
    for command in commands {
        let prompt = command.split_once(' ').and_then(|(head, pattern)| {
            let key = match head {
                "s" | "S" | "K" | "/" | "?" => head,
                "Alt-K" => "<A-K>",
                _ => return None,
            };
            Some((key, pattern))
        });
        if let Some((key, pattern)) = prompt {
            press(state, &format!("{key}{pattern}<Enter>"));
        } else if command.starts_with(':') {
            press(state, &format!("{command}<Enter>"));
        } else {
            let keys = CanonicalKeys::parse(command.clone()).expect("solution keys");
            for event in keys.events() {
                common::key(state, event.code, event.modifiers);
            }
        }
    }
}

#[track_caller]
fn assert_view_scenario_at(command: &str, cols: u16, rows: u16) {
    let scenarios = teaching(command);
    assert!(!scenarios.is_empty(), "no scenario teaches {command}");
    for scenario in scenarios {
        let id = scenario.id.to_string();
        let commands = scenario.solution.commands.clone();
        let mut state = play_sized(scenario, cols, rows);
        let screen = Screen::draw(&state, cols, rows);
        let body = screen.body(Panel::Current);
        assert!(!body.is_empty(), "{id}: editor panel found");
        assert_ne!(
            body,
            screen.body(Panel::Target),
            "{id}: the target panel already looks like the start"
        );

        type_solution(&mut state, &commands);

        assert!(completed(&state), "{id} at {cols}x{rows}");
    }
}

#[test]
fn test_785_zt_has_a_solvable_scenario() {
    assert_view_scenario_at("zt", 80, 24);
    assert_view_scenario_at("zt", 200, 60);
}

#[test]
fn test_785_zz_has_a_solvable_scenario() {
    assert_view_scenario_at("zz", 80, 24);
    assert_view_scenario_at("zz", 200, 60);
}

#[test]
fn test_785_zb_has_a_solvable_scenario() {
    assert_view_scenario_at("zb", 80, 24);
    assert_view_scenario_at("zb", 200, 60);
}

#[test]
fn test_785_zm_has_a_solvable_scenario() {
    assert_view_scenario_at("zm", 80, 24);
    assert_view_scenario_at("zm", 200, 60);
}

/// Passes before the change: the #629 revert was caused by scenarios this guards.
#[test]
fn test_629_every_bundled_solution_completes_at_both_sizes() {
    let mut failed = Vec::new();
    for scenario in ScenarioLoader::new()
        .load_from_embedded("en")
        .expect("bundled scenarios load")
    {
        for (cols, rows) in [(80, 24), (200, 60)] {
            let commands = scenario.solution.commands.clone();
            let mut state = play_sized(scenario.clone(), cols, rows);
            type_solution(&mut state, &commands);
            if !completed(&state) {
                failed.push(format!("{} at {cols}x{rows}", scenario.id));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The bundled scroll scenario starts with its cursor already in view (#788).
#[test]
fn test_629_page_up_clamp_scenario_starts_with_the_cursor_in_view() {
    let state = play_sized(bundled("scroll_page_up_clamp_001"), 80, 40);

    let shown = Screen::draw(&state, 80, 40).lines(Panel::Current);

    assert_eq!(shown.first(), Some(&3));
}

#[test]
fn test_799_cursor_after_wide_characters_stays_in_the_panel() {
    let line = format!("{}Z", "\u{4e2d}".repeat(40));
    let mut state = editor(&line, None);
    resize(&mut state, 80, 24);

    press(&mut state, "gl");

    let row = Screen::draw(&state, 80, 24).cursor_row(Panel::Current);
    assert!(
        row.is_some_and(|row| row.contains('Z')),
        "cursor is off the panel"
    );
}
