//! Driver for the P2-P4 batch: named keys, screen cells and TOML fixtures.

use crate::common::{app, clock, content, key, scenario, start_first, update};
use crossterm::event::{KeyCode, KeyModifiers};
use helix_trainer::config::{Scenario, ScenarioLoader};
use helix_trainer::gamification::UserProfile;
use helix_trainer::helix::Language;
use helix_trainer::ui::layout::Viewport;
use helix_trainer::ui::state::TypedScreen;
use helix_trainer::ui::{AppState, Message, render};
use ratatui::{Terminal, backend::TestBackend, style::Color};

/// `<Esc>`, `<Enter>`, `<Tab>`, `<BS>`, `<A-x>`, `<C-x>` and `<G-x>` (`AltGr`: Ctrl+Alt).
pub(crate) fn press(state: &mut AppState, keys: &str) {
    let mut rest = keys;
    while let Some(ch) = rest.chars().next() {
        let (code, modifiers, len) = token(rest).unwrap_or_else(|| {
            let modifiers = if ch.is_uppercase() {
                KeyModifiers::SHIFT
            } else {
                KeyModifiers::NONE
            };
            (KeyCode::Char(ch), modifiers, ch.len_utf8())
        });
        key(state, code, modifiers);
        rest = &rest[len..];
    }
}

fn token(rest: &str) -> Option<(KeyCode, KeyModifiers, usize)> {
    for (name, code) in [
        ("<Esc>", KeyCode::Esc),
        ("<Enter>", KeyCode::Enter),
        ("<Tab>", KeyCode::Tab),
        ("<BS>", KeyCode::Backspace),
    ] {
        if rest.starts_with(name) {
            return Some((code, KeyModifiers::NONE, name.len()));
        }
    }
    for (prefix, modifiers) in [
        ("<A-", KeyModifiers::ALT),
        ("<C-", KeyModifiers::CONTROL),
        ("<G-", KeyModifiers::CONTROL.union(KeyModifiers::ALT)),
    ] {
        if let Some(tail) = rest.strip_prefix(prefix)
            && let Some(ch) = tail.chars().next()
            && tail[ch.len_utf8()..].starts_with('>')
        {
            let len = prefix.len() + ch.len_utf8() + 1;
            return Some((KeyCode::Char(ch), modifiers, len));
        }
    }
    None
}

/// A task whose target is never reached, so every key is applied.
pub(crate) fn editor_at(
    setup: &str,
    cursor: (usize, usize),
    language: Option<Language>,
) -> AppState {
    let mut task = scenario("accept_b788", setup, cursor, "unreachable target", (0, 0));
    task.setup.language = language;
    let mut state = app(vec![task], UserProfile::new(), clock());
    start_first(&mut state);
    state
}

pub(crate) fn editor(setup: &str, language: Option<Language>) -> AppState {
    editor_at(setup, (0, 0), language)
}

#[track_caller]
pub(crate) fn assert_keys_in(language: Option<Language>, setup: &str, keys: &str, expected: &str) {
    let mut state = editor(setup, language);
    press(&mut state, keys);
    assert_eq!(content(&state), expected, "keys {keys:?} on {setup:?}");
}

#[track_caller]
pub(crate) fn assert_keys(setup: &str, keys: &str, expected: &str) {
    assert_keys_in(None, setup, keys, expected);
}

/// `count` numbered lines, `line 001` first.
pub(crate) fn numbered(count: usize) -> String {
    (1..=count)
        .map(|n| format!("line {n:03}"))
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn resize(state: &mut AppState, cols: u16, rows: u16) {
    update(state, Message::Resize(Viewport::new(cols, rows)));
}

/// Which half of the editor pair to read.
#[derive(Clone, Copy)]
pub(crate) enum Panel {
    Current,
    Target,
}

/// The rows of the last frame, one `String` per cell.
pub(crate) struct Screen {
    rows: Vec<Vec<(String, bool)>>,
}

impl Screen {
    pub(crate) fn draw(state: &AppState, cols: u16, rows: u16) -> Self {
        let mut terminal = Terminal::new(TestBackend::new(cols, rows)).expect("test terminal");
        terminal
            .draw(|frame| render(frame, state))
            .expect("render succeeds");
        let cells: Vec<(String, bool)> = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| (cell.symbol().to_string(), cell.bg == Color::White))
            .collect();
        Self {
            rows: cells.chunks(usize::from(cols)).map(<[_]>::to_vec).collect(),
        }
    }

    fn half(row: &[(String, bool)], panel: Panel) -> &[(String, bool)] {
        let (left, right) = row.split_at(row.len() / 2);
        match panel {
            Panel::Current => left,
            Panel::Target => right,
        }
    }

    /// The numbers of the `line NNN` rows a panel shows, top to bottom.
    pub(crate) fn lines(&self, panel: Panel) -> Vec<usize> {
        self.rows
            .iter()
            .filter_map(|row| {
                let text: String = Self::half(row, panel)
                    .iter()
                    .map(|c| c.0.as_str())
                    .collect();
                let tail = text.split_once("line ")?.1;
                let digits: String = tail.chars().take_while(char::is_ascii_digit).collect();
                digits.parse().ok()
            })
            .collect()
    }

    /// The cells inside the editor panel borders, comparable between the two panels.
    pub(crate) fn body(&self, panel: Panel) -> Vec<Vec<(String, bool)>> {
        self.rows
            .iter()
            .map(|row| Self::half(row, panel))
            .skip_while(|row| {
                !row.iter()
                    .map(|c| c.0.as_str())
                    .collect::<String>()
                    .contains("State")
            })
            .skip(1)
            .map_while(|row| {
                let start = row.iter().position(|c| c.0 == "\u{2502}")?;
                let end = row.iter().rposition(|c| c.0 == "\u{2502}")?;
                Some(row.get(start + 1..end)?.to_vec())
            })
            .collect()
    }

    /// The text of the panel row that holds the cursor cell.
    pub(crate) fn cursor_row(&self, panel: Panel) -> Option<String> {
        self.rows
            .iter()
            .map(|row| Self::half(row, panel))
            .find(|row| row.iter().any(|c| c.1))
            .map(|row| row.iter().map(|c| c.0.as_str()).collect())
    }
}

/// Load one scenario written as TOML.
pub(crate) fn load_toml(toml: &str) -> Result<Scenario, String> {
    let dir = tempfile::tempdir().expect("create temp dir");
    let root = dir.path().canonicalize().expect("canonical temp dir");
    let path = root.join("fixture.toml");
    std::fs::write(&path, toml).expect("write fixture");
    ScenarioLoader::with_allowed_paths(vec![root])
        .load(&path)
        .map_err(|e| format!("{e:?}"))?
        .into_iter()
        .next()
        .ok_or_else(|| "no scenario".to_string())
}

/// A scenario file; `metadata` is appended under `[scenarios.metadata]`.
pub(crate) fn scenario_toml(
    content: &str,
    cursor: (usize, usize),
    target_cursor: (usize, usize),
    commands: &str,
    metadata: &str,
) -> String {
    format!(
        r#"
[[scenarios]]
id = "fixture_001"
name = "fixture"
description = "fixture"

[scenarios.setup]
file_content = """{content}"""
cursor_position = [{}, {}]

[scenarios.target]
file_content = """{content}"""
cursor_position = [{}, {}]

[scenarios.solution]
commands = [{commands}]
description = "fixture"

[scenarios.scoring]
optimal_count = 1
max_points = 100
tolerance = 0

[scenarios.metadata]
{metadata}
"#,
        cursor.0, cursor.1, target_cursor.0, target_cursor.1
    )
}

pub(crate) fn completed(state: &AppState) -> bool {
    match &state.screen {
        TypedScreen::Task(_) | TypedScreen::Results(_) => crate::common::is_completed(state),
        _ => panic!("neither task nor results screen"),
    }
}
