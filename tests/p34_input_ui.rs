//! P3-P4 batch, keyboard input, prompt feedback and rendering (#668, #778, #781, #766).

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;
#[path = "p34/keys.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod keys;

use common::{content, screen_text};
use helix_trainer::gamification::{PreviousCopy, QuarantineOutcome};
use helix_trainer::ui::state::Quarantine;
use helix_trainer::ui::{Notification, NotificationType, render};
use keys::{assert_keys, editor, press};
use ratatui::{Terminal, backend::TestBackend, buffer::Cell};

#[test]
fn test_668_invalid_select_regex_is_reported() {
    let mut state = editor("abc\n", None);

    press(&mut state, "%s(<Enter>");

    assert_eq!(content(&state), "abc\n");
    assert!(
        state
            .ui
            .notifications
            .visible()
            .any(|n| n.message().to_lowercase().contains("regex")),
        "no message about the regex"
    );
}

#[test]
fn test_778_find_takes_a_non_ascii_character() {
    assert_keys("ab \u{e9}x\n", "f\u{e9}d", "x\n");
}

#[test]
fn test_778_replace_takes_a_non_ascii_character() {
    assert_keys("ab\n", "r\u{e9}", "\u{e9}b\n");
}

#[test]
fn test_778_prompt_takes_non_ascii_text() {
    assert_keys("a\u{e9}b\u{e9}\n", "%s\u{e9}<Enter>d", "ab\n");
}

#[test]
fn test_778_surround_takes_a_non_ascii_character() {
    assert_keys("ab\n", "ms\u{e9}", "\u{e9}a\u{e9}b\n");
}

#[test]
fn test_781_combining_mark_is_drawn_on_the_cursor_line() {
    let mut state = editor("e\u{301}x\n", None);
    press(&mut state, "l");

    assert!(screen_text(&state).contains("e\u{301}x"));
}

#[test]
fn test_766_banner_leaves_the_toast_title_readable() {
    let mut state = editor("abc\n", None);
    state.progress.quarantine_profile(Quarantine {
        backup: QuarantineOutcome::BackedUp("/tmp/profile.json.corrupt".into()),
        previous: PreviousCopy::Available,
    });
    state.ui.notifications.clear();
    let toast = Notification::new(NotificationType::StreakFreezeUsed);
    let title = toast.title();
    state.ui.notifications.push(toast);
    let mut terminal = Terminal::new(TestBackend::new(80, 24)).expect("test terminal");

    terminal
        .draw(|frame| render(frame, &state))
        .expect("render succeeds");

    let screen: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(Cell::symbol)
        .collect();
    assert!(screen.contains(&title), "toast title {title:?} is covered");
}
