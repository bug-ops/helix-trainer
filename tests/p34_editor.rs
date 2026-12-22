//! P3-P4 batch, editor behaviour. Expected buffers were recorded from hx 25.07.1.

#[path = "acceptance_batch/common.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod common;
#[path = "p34/keys.rs"]
#[expect(dead_code, reason = "shared driver, only part of it is used here")]
mod keys;

use common::{app, clock, content, scenario, start_first};
use helix_trainer::config::ScenarioLoader;
use helix_trainer::gamification::{Progress, Quest, QuestDifficulty, QuestType, UserProfile};
use helix_trainer::ids::{NormalizedCommand, QuestId};
use helix_trainer::learning::ProgressTracker;
use helix_trainer::time::Clock;
use keys::{assert_keys, editor, press};
use std::num::NonZeroU32;

macro_rules! hx_case {
    ($name:ident, $setup:expr, $keys:expr, $expected:expr) => {
        #[test]
        fn $name() {
            assert_keys($setup, $keys, $expected);
        }
    };
}

hx_case!(
    test_779_s_widens_matches_to_graphemes,
    "e\u{301}\n",
    "%sx*<Enter>r@",
    "@@"
);

hx_case!(
    test_780_delete_takes_the_grapheme,
    "e\u{301}x\n",
    "d",
    "x\n"
);
hx_case!(
    test_780_change_takes_the_grapheme,
    "e\u{301}x\n",
    "c@<Esc>",
    "@x\n"
);
hx_case!(
    test_780_yank_takes_the_grapheme,
    "e\u{301}x\n",
    "yp",
    "e\u{301}e\u{301}x\n"
);
hx_case!(
    test_780_replace_takes_the_grapheme,
    "e\u{301}x\n",
    "rz",
    "zx\n"
);

hx_case!(
    test_773_word_motion_keeps_crlf_whole,
    "ab\r\ncd\r\n",
    "wwwr@",
    "ab\r\n@@@"
);

hx_case!(
    test_763_linewise_paste_adds_no_separator,
    "}\n",
    "jhc@<Esc>p",
    "}@\n"
);

hx_case!(
    test_723_join_keeps_later_cursors,
    "ab\n  cd\n  ef\n",
    "3CJd",
    "bcdef\n"
);

hx_case!(
    test_721_counted_goto_line_moves_in_select_mode,
    "abc\ndef\nghi\n",
    "v2Gd",
    "abc\nef\nghi\n"
);

hx_case!(
    test_718_inside_arbitrary_delimiter,
    "x |bold| y\n",
    "fomi|d",
    "x || y\n"
);
hx_case!(
    test_718_around_arbitrary_delimiter,
    "x _bold_ y\n",
    "foma_d",
    "x  y\n"
);

hx_case!(
    test_674_slash_register_holds_the_search,
    "bar foo\n",
    "/foo<Enter>\"/P",
    "bar foofoo\n"
);
hx_case!(
    test_674_select_regex_sets_the_search,
    "foo x foo y\n",
    "xsfoo<Enter>,nd",
    "foo x  y\n"
);
hx_case!(
    test_674_invalid_search_replaces_the_older_one,
    "a b a b\n",
    "/b<Enter>/(<Enter>nd",
    "a  a b\n"
);

hx_case!(
    test_764_missing_pair_is_reported_after_from,
    "abc\n",
    "mr(d",
    "bc\n"
);

hx_case!(test_619_named_macro_replays, "abcd\n", "\"aQdQ\"aq", "cd\n");

hx_case!(
    test_720_rotate_primary_forward,
    "a1 a2 a3\n",
    "%sa<Enter>),d",
    "a1 2 a3\n"
);
hx_case!(
    test_720_goto_last_modification,
    "abc\ndef\n",
    "jiXY<Esc>ggg.iZ<Esc>",
    "abc\nXYZdef\n"
);

hx_case!(
    test_720_rotate_primary_backward,
    "a1 a2 a3\n",
    "%sa<Enter>(,d",
    "a1 a2 3\n"
);
hx_case!(
    test_773_word_delete_takes_the_whole_crlf,
    "a\r\nx\r\n",
    "wd",
    "x\r\n"
);
hx_case!(
    test_780_delete_takes_a_zwj_emoji,
    "\u{1f469}\u{200d}\u{1f4bb}x\n",
    "d",
    "x\n"
);
hx_case!(
    test_619_counted_named_replay,
    "abcdef\n",
    "\"aQdQ\"a2q",
    "def\n"
);

/// `keys` must leave the text as it was after `setup_keys`.
#[track_caller]
fn assert_refused(setup_keys: &str, keys: &str) {
    let mut state = editor("fn\n", None);
    press(&mut state, setup_keys);
    let before = content(&state);

    press(&mut state, keys);

    assert!(
        content(&state) == before,
        "{keys:?} changed {} chars to {}",
        before.chars().count(),
        content(&state).chars().count()
    );
    assert!(!state.ui.notifications.is_empty(), "no visible message");
}

#[test]
fn test_672_replay_beyond_the_budget_is_refused() {
    assert_refused("ix<Esc>Q999.Q", "11q");
}

#[test]
fn test_721_counted_gg_advances_the_gg_quest() {
    let clock = clock();
    let quest = Quest::new(
        QuestId::parse("accept_gg").expect("quest id"),
        QuestType::CommandPractice {
            command: NormalizedCommand::from_raw("gg").expect("command"),
            progress: Progress::new(NonZeroU32::new(5).expect("non-zero")),
        },
        QuestDifficulty::Easy,
    );
    let mut profile = UserProfile::new();
    profile.set_daily_quests(vec![quest]);
    profile.set_last_quest_refresh(clock.now());
    let task = scenario(
        "accept_gg",
        "a\nb\nc\n",
        (0, 0),
        "unreachable target",
        (0, 0),
    );
    let mut state = app(vec![task], profile, clock);
    start_first(&mut state);

    press(&mut state, "2gg");

    let quest = &state.progress.profile.daily_quests()[0];
    assert_eq!(
        quest.id.as_str(),
        "accept_gg",
        "the quest under test is still active"
    );
    assert_eq!(quest.quest_type().current(), 1);
}

#[test]
fn test_720_new_motions_are_taught_by_scenarios() {
    let scenarios = ScenarioLoader::new()
        .load_from_embedded("en")
        .expect("bundled scenarios load");

    for command in ["(", ")", "g."] {
        assert!(
            scenarios.iter().any(|s| s
                .metadata
                .commands_taught
                .iter()
                .any(|taught| taught.as_str() == command)),
            "no scenario teaches {command}"
        );
    }
}
