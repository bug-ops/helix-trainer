//! Holdout, P2-P4 batch, view (#629, #799).

#[path = "b788/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod b788;
#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;

use b788::{Panel, Screen, editor, editor_at, numbered, press, resize};
use common::{app, clock, content, scenario, update};
use helix_trainer::gamification::UserProfile;
use helix_trainer::ui::Message;

#[test]
fn test_629_half_pages_down_and_up_at_80x24() {
    let mut state = editor(&numbered(100), None);
    resize(&mut state, 80, 24);

    press(&mut state, "<C-d><C-d><C-u>i@<Esc>");

    assert!(content(&state).contains("@line 004"));
}

#[test]
fn test_629_arcade_pages_by_its_own_panel() {
    let task = scenario(
        "accept_arcade",
        &numbered(100),
        (0, 0),
        "unreachable",
        (0, 0),
    );
    let mut state = app(vec![task], UserProfile::new(), clock());
    resize(&mut state, 80, 24);
    update(&mut state, Message::SelectArcadeMode);
    for _ in 0..3 {
        update(&mut state, Message::MiniGameTick);
    }

    press(&mut state, "<C-f>");

    let row = Screen::draw(&state, 80, 24).cursor_row(Panel::Current);
    assert!(
        row.as_deref().is_some_and(|row| row.contains("line 009")),
        "cursor row: {row:?}"
    );
}

#[test]
fn test_799_cursor_inside_a_wide_line_stays_in_the_panel() {
    let wide = "\u{4e2d}".repeat(40);
    let mut state = editor(&format!("{wide}Z{wide}"), None);
    resize(&mut state, 80, 24);

    press(&mut state, "fZ");

    let row = Screen::draw(&state, 80, 24).cursor_row(Panel::Current);
    assert!(
        row.is_some_and(|row| row.contains('Z')),
        "cursor is off the panel"
    );
}

#[test]
fn test_784_zk_scrolls_the_drawn_window_up() {
    let mut state = editor_at(&numbered(100), (49, 0), None);
    resize(&mut state, 80, 40);
    press(&mut state, "zz");
    let before = Screen::draw(&state, 80, 40).lines(Panel::Current);

    press(&mut state, "zk");
    let after = Screen::draw(&state, 80, 40).lines(Panel::Current);

    assert_eq!(after.first(), before.first().map(|n| n - 1).as_ref());
}
