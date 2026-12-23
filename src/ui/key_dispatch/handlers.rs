//! Screen-specific keyboard event handlers
//!
//! Each handler function processes keyboard input for a specific screen.
//!
//! # Key Mapping Architecture
//!
//! This module converts `KeyEvent` to `Message` for the Elm Architecture.
//! Multi-key command handling (gg, dd, fx, rx, 3j) is delegated to
//! `InputStateMachine` in the command handlers (`gameplay.rs`, `minigame.rs`).
//!
//! ## Data Flow
//!
//! ```text
//! KeyEvent -> handle_*_keys() -> Message::ExecuteCommand
//!          -> update() -> handle_execute_command()
//!          -> InputStateMachine::process_key() -> execute
//! ```
//!
//! Menu navigation uses the same machine through `Message::MenuKey`
//! (see `MenuData::input_state`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::borrow::Cow;

use crate::input::keymap::{CanonicalKeys, GameplayKey, PhysicalKey};
use crate::ui::state::InputStateAccess;
use crate::ui::{AppState, Message, NavTarget, state::TypedScreen};

use crate::helix::keys::key_mapping::arrow_movement;
use crate::helix::keys::{InputStateMachine, KeyRule, handle_insert_mode_input};

/// Handle keyboard events on profile and statistics screens
pub(crate) fn handle_profile_stats_keys(key: KeyEvent, state: &AppState) -> Option<Message> {
    // Ctrl-Q returns to menu (unified exit key)
    if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(Message::BackToMenu);
    }

    match key.code {
        KeyCode::Esc | KeyCode::Char('m') => Some(Message::BackToMenu),
        KeyCode::Char('q') => Some(Message::QuitApp),
        KeyCode::Char('r') => Some(Message::StartReviewSession),
        KeyCode::Char('s')
            if matches!(
                state.screen,
                TypedScreen::Profile(_) | TypedScreen::Achievements(_)
            ) =>
        {
            Some(Message::ShowStatistics)
        }
        KeyCode::Char('p')
            if matches!(
                state.screen,
                TypedScreen::Statistics(_) | TypedScreen::Achievements(_)
            ) =>
        {
            Some(Message::ShowProfile)
        }
        KeyCode::Char('a')
            if matches!(
                state.screen,
                TypedScreen::Profile(_) | TypedScreen::Statistics(_)
            ) =>
        {
            Some(Message::ShowAchievements)
        }
        KeyCode::Down | KeyCode::Char('j')
            if matches!(state.screen, TypedScreen::Achievements(_)) =>
        {
            Some(Message::ScrollAchievements(1))
        }
        KeyCode::Up | KeyCode::Char('k')
            if matches!(state.screen, TypedScreen::Achievements(_)) =>
        {
            Some(Message::ScrollAchievements(-1))
        }
        KeyCode::Char('M') => Some(Message::ToggleSound),
        _ => None,
    }
}

/// Handle keyboard events on the main menu screen
///
/// Read-only: counts, `g` leader sequences and `j`/`k`/`G` go to the menu's
/// `InputStateMachine` through [`Message::MenuKey`], which `update()` drives. Action keys
/// (`q`, `m`, `r`, `p`, `s`, `a`, `f`, `M`) only apply while no multi-key sequence is pending.
///
/// Supports Helix-style navigation:
/// - j/k: move down/up
/// - 5j/10k: move down/up by count
/// - gg: jump to first item
/// - G: jump to last item
/// - 15G/15gg: jump to item 15
#[expect(
    clippy::match_same_arms,
    reason = "arms stay apart to document each case"
)]
pub(crate) fn handle_menu_keys(key: KeyEvent, state: &AppState) -> Option<Message> {
    // Ctrl-Q exits application from anywhere
    if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(Message::QuitApp);
    }

    let pending =
        matches!(&state.screen, TypedScreen::Menu(data) if !data.input_state.state().is_base());

    match key.code {
        // A pending sequence swallows Esc; otherwise go back to mode selection
        KeyCode::Esc if pending => Some(Message::MenuKey(key)),
        KeyCode::Esc => Some(Message::NavigateTo(NavTarget::ModeSelection)),
        KeyCode::Enter => Some(Message::MenuSelect),
        KeyCode::Up => Some(Message::MenuUp),
        KeyCode::Down => Some(Message::MenuDown),
        KeyCode::Char(_) if pending => Some(Message::MenuKey(key)),
        KeyCode::Char('q') => Some(Message::QuitApp),
        KeyCode::Char('m') => Some(Message::NavigateTo(NavTarget::ModeSelection)),
        KeyCode::Char('r') => Some(Message::StartReviewSession),
        KeyCode::Char('p') => Some(Message::ShowProfile),
        KeyCode::Char('s') => Some(Message::ShowStatistics),
        KeyCode::Char('a') => Some(Message::ShowAchievements),
        KeyCode::Char('f') => Some(Message::ShowCategoryFilters),
        KeyCode::Char('M') => Some(Message::ToggleSound),
        // A bare `G` binds nothing in the machine's base state, so it is not a sequence
        KeyCode::Char('G') => Some(Message::MenuJumpToLast),
        KeyCode::Char('j' | 'k' | 'g' | '0'..='9') => Some(Message::MenuKey(key)),
        _ => None,
    }
}

/// Handle special UI keys on task screen (F1, Ctrl+Q)
///
/// Only non-printable chords live here, so no text a user can type (`?` in
/// Insert mode, a prompt or a command argument) is ever swallowed (#509).
fn handle_task_special_keys(key: KeyEvent) -> Option<Message> {
    match (key.code, key.modifiers) {
        // F1 is the only hint key
        (KeyCode::F(1), _) => Some(Message::ShowHint),
        // Ctrl+Q abandons scenario (Esc is needed for Helix insert mode exit)
        (KeyCode::Char('q'), KeyModifiers::CONTROL) => Some(Message::AbandonScenario),
        _ => None,
    }
}

/// Check if current gameplay session is in Insert mode
///
/// Works for both training mode (Task screen) and arcade mode (`MiniGame` screen).
pub(super) fn is_gameplay_insert_mode(state: &AppState) -> bool {
    match &state.screen {
        TypedScreen::Task(task_data) => task_data.session.playable().is_insert_mode(),
        TypedScreen::MiniGame(_) => state
            .minigame_session()
            .is_some_and(crate::minigame::MiniGameSession::is_insert_mode),
        _ => false,
    }
}

/// Get the gameplay `InputStateMachine` for the current screen, if any.
///
/// Works for both training mode (Task screen) and arcade mode (`MiniGame`
/// screen). Used to check for a pending prefix/command-line state before
/// routing keys that would otherwise bypass the state machine (Esc, arrows).
pub(super) fn gameplay_input_state(state: &AppState) -> Option<&InputStateMachine> {
    match &state.screen {
        TypedScreen::Task(task_data) => Some(task_data.input_state()),
        TypedScreen::MiniGame(minigame_data) => Some(minigame_data.input_state()),
        _ => None,
    }
}

/// Handle gameplay input (insert mode or normal mode command)
///
/// Shared logic for both training and arcade modes.
/// In normal mode, passes keys directly to the message handler where
/// `InputStateMachine` processes multi-key sequences (gg, dd, fx, rx, 3j).
///
/// `make_message` receives both the canonical key(s) to dispatch and the
/// physically-typed key (for `KeyHistory` display, which must show what
/// the user actually pressed, not the translated command).
fn handle_gameplay_input<F>(key: KeyEvent, state: &AppState, make_message: F) -> Option<Message>
where
    F: FnOnce(GameplayKey, Cow<'static, str>) -> Message,
{
    if is_gameplay_insert_mode(state) {
        // Insert mode is raw character insertion, never translated by the
        // keymap overlay: only the normal-mode branch below consults it.
        // Translating here would corrupt typing for any remapped letter.
        return handle_insert_mode_input(key)
            .map(|typed| make_message(GameplayKey::Typed(typed.clone()), typed));
    }

    // A pending argument or prompt takes the key as typed, never as a command chord: no
    // composed-character rewrite, no remap, no arrow mapping.
    match gameplay_input_state(state).map(|machine| machine.state().key_rule(key)) {
        Some(KeyRule::Take(taken)) => {
            let keys = match taken.code {
                KeyCode::Char(_) => CanonicalKeys::literal(taken),
                _ => CanonicalKeys::from_event(taken),
            }?;
            let typed = keys.to_cow();
            return Some(make_message(keys.into(), typed));
        }
        Some(KeyRule::Ignore) => return None,
        Some(KeyRule::Command) | None => {}
    }

    // Normal mode: the keymap overlay is consulted first, directly on the
    // raw physical key, before the stock arrow-key mapping and before
    // `CanonicalKeys::from_event` - only a miss falls through to the stock
    // path. A state with `key_context() == None` is never translated here.
    //
    // `key_context()` maps `CountPending`/`RegisterOpPending` to the same
    // `KeyContext::Base` lookup table as literal `Base` (a count prefix or
    // register selector doesn't change which command a key invokes), but
    // a *multi-token* expansion can only ever be dispatched by resetting
    // to `Base` (see `InputStateMachine::apply_canonical_expansion`) - so
    // it must not be used while the machine is actually mid-count or
    // mid-register-select, or the count/register context would be
    // silently discarded from underneath it. A single-token translation
    // has no such restriction: it's dispatched by continuing from
    // wherever the machine currently is (e.g. `3` + a remapped `G` ->
    // `k` still yields "3k", exactly like the un-remapped key would).
    if let Some(machine) = gameplay_input_state(state)
        && let Some(context) = machine.state().key_context()
        && let Some(canonical) = state
            .config
            .keymap
            .lookup(context, PhysicalKey::from_event(key))
        && (canonical.is_single_token() || machine.state().is_base())
    {
        let typed = Cow::Owned(PhysicalKey::from_event(key).label());
        return Some(make_message(canonical.clone().into(), typed));
    }

    // Normal mode: check if arrow keys should be mapped to movement commands
    // Only map if no modifiers are pressed (to avoid conflicts with Ctrl+Arrow, Alt+Arrow, etc.)
    if state.config.persistent.enable_arrow_keys_in_normal_mode
        && key.modifiers.is_empty()
        && let Some(movement) = arrow_movement(key.code)
        && let Some(keys) = CanonicalKeys::from_event(movement)
    {
        let typed = Cow::Owned(PhysicalKey::from_event(key).label());
        return Some(make_message(keys.into(), typed));
    }

    // Normal mode: convert key to string for InputStateMachine
    // State machine handles multi-key commands in gameplay.rs/minigame.rs
    let keys = CanonicalKeys::from_event(key)?;
    let typed = keys.to_cow();
    Some(make_message(keys.into(), typed))
}

/// Dispatch `key` as gameplay input on the current training or arcade screen.
///
/// Skips the screen-level shortcuts (hint dismissal, pause) that
/// [`handle_task_keys`] and [`handle_minigame_keys`] apply first.
pub(super) fn handle_gameplay_key(key: KeyEvent, state: &AppState) -> Option<Message> {
    match &state.screen {
        TypedScreen::Task(_) => handle_gameplay_input(key, state, |keys, typed| {
            Message::ExecuteCommand { keys, typed }
        }),
        TypedScreen::MiniGame(_) => handle_gameplay_input(key, state, |keys, typed| {
            Message::MiniGameCommand { keys, typed }
        }),
        _ => None,
    }
}

/// Handle keyboard events on the task screen
pub(crate) fn handle_task_keys(key: KeyEvent, state: &AppState) -> Option<Message> {
    // Check special UI keys first
    if let Some(msg) = handle_task_special_keys(key) {
        return Some(msg);
    }

    // If hint panel is visible, Escape dismisses it without counting as a game action.
    // Skip this while in Insert mode so Escape exits Insert mode first (matching the
    // arcade path); a second Escape then closes the panel.
    if key.code == KeyCode::Esc
        && let TypedScreen::Task(task_data) = &state.screen
        && task_data.hint.is_shown()
        && !is_gameplay_insert_mode(state)
    {
        return Some(Message::ShowHint);
    }

    // Handle gameplay input (insert mode or normal mode)
    handle_gameplay_input(key, state, |keys, typed| Message::ExecuteCommand {
        keys,
        typed,
    })
}

/// Handle keyboard events on the results screen
///
/// Key bindings:
/// - `r` - Retry current scenario
/// - `n` - Navigate to next lesson in filtered list
/// - `l` - Navigate to scenario list (Menu screen)
/// - `m` - Return to mode selection (main menu)
/// - `p` - Show profile
/// - `q` - Quit application
/// - `Ctrl-Q` - Return to mode selection
pub(crate) fn handle_results_keys(key: KeyEvent) -> Option<Message> {
    // Ctrl-Q returns to menu (unified exit key)
    if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(Message::BackToMenu);
    }

    match key.code {
        KeyCode::Char('q') => Some(Message::QuitApp),
        KeyCode::Char('r') => Some(Message::RetryScenario),
        KeyCode::Char('n') => Some(Message::NextLesson),
        KeyCode::Char('l') => Some(Message::GoToScenarioList),
        KeyCode::Char('m') => Some(Message::BackToMenu),
        KeyCode::Char('p') => Some(Message::ShowProfile),
        KeyCode::Char('M') => Some(Message::ToggleSound),
        _ => None,
    }
}

/// Handle keyboard events on the end-game summary screen
///
/// Key bindings:
/// - `r` - Start a review session
/// - `a` - Select Arcade mode
/// - `l` - Navigate to scenario list (Menu screen)
/// - `m` / `Esc` - Return to mode selection (main menu)
/// - `q` - Quit application
/// - `Ctrl-Q` - Return to mode selection
///
/// No `p` (profile) key: this screen is reached only via the Results `(n)`
/// key and has no `ReturnDestination` variant to return to, so a Profile
/// detour would strand the user - see `ReturnDestination` in `ui::state::screen`.
pub(crate) fn handle_end_game_summary_keys(key: KeyEvent) -> Option<Message> {
    // Ctrl-Q returns to menu (unified exit key)
    if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(Message::BackToMenu);
    }

    match key.code {
        KeyCode::Char('q') => Some(Message::QuitApp),
        KeyCode::Char('r') => Some(Message::StartReviewSession),
        KeyCode::Char('a') => Some(Message::SelectArcadeMode),
        KeyCode::Char('l') => Some(Message::NavigateTo(NavTarget::MainMenu)),
        KeyCode::Esc | KeyCode::Char('m') => Some(Message::BackToMenu),
        KeyCode::Char('M') => Some(Message::ToggleSound),
        _ => None,
    }
}

/// Handle keyboard events on the review session screen
pub(crate) fn handle_review_keys(key: KeyEvent) -> Option<Message> {
    // Ctrl-Q abandons review session (unified exit key)
    if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(Message::AbandonReviewSession);
    }

    match key.code {
        KeyCode::Char('s') => Some(Message::CompleteReviewCommand {
            outcome: crate::ui::state::ReviewOutcome::Recalled,
        }),
        KeyCode::Char('f') => Some(Message::CompleteReviewCommand {
            outcome: crate::ui::state::ReviewOutcome::Forgot,
        }),
        KeyCode::Esc => Some(Message::AbandonReviewSession),
        KeyCode::Char('q') => Some(Message::QuitApp),
        _ => None,
    }
}

/// Handle keyboard events on category filters screen
///
/// Key bindings:
/// - `j` or `Down` - Move selection down (`CategoryFilterDown`)
/// - `k` or `Up` - Move selection up (`CategoryFilterUp`)
/// - `Space` or `Enter` - Toggle selected category filter (`CategoryFilterToggle`)
/// - `a` - Select all (clear filters) (`CategoryFilterSelectAll`)
/// - `Esc` or `q` - Return to previous screen (`BackToMenu`)
/// - `Ctrl-Q` - Return to previous screen (`BackToMenu`)
pub(crate) fn handle_category_filters_keys(key: KeyEvent) -> Option<Message> {
    // Ctrl-Q returns to previous screen (unified exit key)
    if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(Message::BackToMenu);
    }

    match key.code {
        KeyCode::Down | KeyCode::Char('j') => Some(Message::CategoryFilterDown),
        KeyCode::Up | KeyCode::Char('k') => Some(Message::CategoryFilterUp),
        KeyCode::Char(' ') | KeyCode::Enter => Some(Message::CategoryFilterToggle),
        KeyCode::Char('a') => Some(Message::CategoryFilterSelectAll),
        KeyCode::Esc | KeyCode::Char('q') => Some(Message::BackToMenu),
        _ => None,
    }
}

/// Handle keyboard events on mode selection screen
pub(crate) fn handle_mode_selection_keys(key: KeyEvent) -> Option<Message> {
    // Ctrl-Q exits application (unified exit key - mode selection is root screen)
    if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(Message::QuitApp);
    }

    match key.code {
        KeyCode::Char('q') => Some(Message::QuitApp),
        KeyCode::Esc => Some(Message::ModeSelectionBack),
        KeyCode::Up | KeyCode::Char('k') => Some(Message::ModeSelectionUp),
        KeyCode::Down | KeyCode::Char('j') => Some(Message::ModeSelectionDown),
        KeyCode::Enter => Some(Message::ModeSelectionSelect),
        KeyCode::Char('r') => Some(Message::StartReviewSession),
        KeyCode::Char('p') => Some(Message::ShowProfile),
        KeyCode::Char('s') => Some(Message::ShowStatistics),
        KeyCode::Char('a') => Some(Message::ShowAchievements),
        KeyCode::Char('M') => Some(Message::ToggleSound),
        _ => None,
    }
}

/// Handle keyboard events on mini-game screen
pub(crate) fn handle_minigame_keys(key: KeyEvent, state: &AppState) -> Option<Message> {
    // Check if game over or paused
    let session = state.minigame_session()?;

    // Ctrl-Q returns to menu from any minigame state (unified exit key)
    if key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL) {
        return Some(Message::MiniGameBackToMenu);
    }

    if session.state().is_game_over() {
        // Game over - only allow quit or back to menu
        return match key.code {
            KeyCode::Char('q') => Some(Message::QuitApp),
            KeyCode::Esc | KeyCode::Char('m') => Some(Message::MiniGameBackToMenu),
            _ => None,
        };
    }

    if session.state().is_paused() {
        // Paused - allow resume, quit, back to menu, view profile/stats, or toggle sound
        return match key.code {
            KeyCode::Esc => Some(Message::ResumeMiniGame),
            KeyCode::Char('q') => Some(Message::MiniGameBackToMenu),
            KeyCode::Char('p') => Some(Message::ShowProfile),
            KeyCode::Char('s') => Some(Message::ShowStatistics),
            KeyCode::Char('a') => Some(Message::ShowAchievements),
            KeyCode::Char('M') => Some(Message::ToggleSound),
            _ => None,
        };
    }

    // In playing state - handle input using shared gameplay logic
    if session.state().is_playing() {
        // In insert mode - use shared handler (includes Esc to exit insert)
        if is_gameplay_insert_mode(state) {
            return handle_gameplay_input(key, state, |keys, typed| Message::MiniGameCommand {
                keys,
                typed,
            });
        }

        // Normal mode - Esc cancels a pending prefix/command-line state
        // (count, g, m, register-select, command-line, ...) if one is
        // active; otherwise it pauses. Without this, a pending state traps
        // every keystroke until it resolves or times out, costing lives.
        if key.code == KeyCode::Esc {
            let has_pending_state = gameplay_input_state(state)
                .is_some_and(crate::helix::keys::InputStateMachine::is_prefix_state);
            if has_pending_state {
                return handle_gameplay_input(key, state, |keys, typed| Message::MiniGameCommand {
                    keys,
                    typed,
                });
            }
            return Some(Message::PauseMiniGame);
        }

        return handle_gameplay_input(key, state, |keys, typed| Message::MiniGameCommand {
            keys,
            typed,
        });
    }

    // Countdown state - Esc pauses
    if key.code == KeyCode::Esc {
        return Some(Message::PauseMiniGame);
    }

    None
}

#[cfg(test)]
mod tests {
    use std::assert_matches;

    use super::*;
    use crate::testing::sid;
    use crate::{
        config::Scenario,
        game::GameSession,
        testing::empty_test_app_state,
        ui::state::{MenuData, TaskData},
    };

    fn create_test_app_state() -> AppState {
        empty_test_app_state()
    }

    /// Build an `Active` `GameSession` for a minimal scenario, used to exercise
    /// insert/normal mode transitions in task-screen key handling tests.
    fn make_active_task_session() -> GameSession<crate::game::Active> {
        use crate::config::{ScenarioMetadata, ScoringConfig, Setup, Solution, TargetState};

        let scenario = Scenario {
            id: sid("test"),
            name: "Test".to_string(),
            description: "Test scenario".to_string(),
            setup: Setup {
                file_content: "test".to_string(),
                language: None,
                cursor: crate::testing::point(0, 0),
            },
            target: TargetState {
                file_content: "test2".to_string(),
                cursor: crate::testing::point(0, 0),
            },
            solution: Solution {
                commands: vec!["x".to_string()],
                description: "Delete char".to_string(),
            },
            scoring: ScoringConfig {
                optimal_count: std::num::NonZeroUsize::new(1).unwrap(),
                max_points: 100,
                tolerance: 0,
            },
            hints: vec![],
            metadata: ScenarioMetadata::default(),
        };

        GameSession::new(scenario).unwrap()
    }

    #[test]
    fn test_menu_key_q_quits() {
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, Some(Message::QuitApp));
    }

    #[test]
    fn test_menu_key_j_goes_to_the_menu_parser() {
        let key = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, Some(Message::MenuKey(key)));
    }

    #[test]
    fn test_menu_key_k_goes_to_the_menu_parser() {
        let key = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, Some(Message::MenuKey(key)));
    }

    #[test]
    fn test_menu_key_enter_selects() {
        let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, Some(Message::MenuSelect));
    }

    #[test]
    fn test_task_key_f1_shows_hint() {
        let key = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);
        let state = create_test_app_state();
        let msg = handle_task_keys(key, &state);
        assert_eq!(msg, Some(Message::ShowHint));
    }

    /// #513: `?` is a gameplay key (backward search), never the hint key.
    #[test]
    fn test_task_key_question_mark_is_backward_search_not_hint() {
        use crate::grammar::commands::CMD_SEARCH_BACKWARD;
        let key = KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE);
        let state = create_test_app_state();
        let msg = handle_task_keys(key, &state);
        assert_eq!(
            msg,
            Some(Message::ExecuteCommand {
                keys: GameplayKey::Keys(crate::testing::keys(CMD_SEARCH_BACKWARD)),
                typed: Cow::Borrowed(CMD_SEARCH_BACKWARD),
            })
        );
    }

    #[test]
    fn test_task_key_h_moves_left() {
        use crate::grammar::commands::CMD_MOVE_LEFT;
        let key = KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE);
        let state = create_test_app_state();
        let msg = handle_task_keys(key, &state);
        assert_eq!(
            msg,
            Some(Message::ExecuteCommand {
                keys: GameplayKey::Keys(crate::testing::keys(CMD_MOVE_LEFT)),
                typed: Cow::Borrowed(CMD_MOVE_LEFT),
            })
        );
    }

    #[test]
    fn test_task_key_ctrl_q_abandons() {
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        let state = create_test_app_state();
        let msg = handle_task_keys(key, &state);
        assert_eq!(msg, Some(Message::AbandonScenario));
    }

    #[test]
    fn test_results_key_r_retries() {
        let key = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE);
        let msg = handle_results_keys(key);
        assert_eq!(msg, Some(Message::RetryScenario));
    }

    #[test]
    fn test_results_key_m_returns_menu() {
        let key = KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE);
        let msg = handle_results_keys(key);
        assert_eq!(msg, Some(Message::BackToMenu));
    }

    #[test]
    fn test_results_key_q_quits() {
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
        let msg = handle_results_keys(key);
        assert_eq!(msg, Some(Message::QuitApp));
    }

    #[test]
    fn test_results_key_ctrl_q_returns_menu() {
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        let msg = handle_results_keys(key);
        assert_eq!(msg, Some(Message::BackToMenu));
    }

    #[test]
    fn test_results_key_n_next_lesson() {
        let key = KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE);
        let msg = handle_results_keys(key);
        assert_eq!(msg, Some(Message::NextLesson));
    }

    #[test]
    fn test_results_key_l_goes_to_list() {
        let key = KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE);
        let msg = handle_results_keys(key);
        assert_eq!(msg, Some(Message::GoToScenarioList));
    }

    #[test]
    fn test_results_key_p_shows_profile() {
        let key = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE);
        let msg = handle_results_keys(key);
        assert_eq!(msg, Some(Message::ShowProfile));
    }

    #[test]
    fn test_menu_key_ctrl_q_quits() {
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, Some(Message::QuitApp));
    }

    #[test]
    fn test_mode_selection_key_ctrl_q_quits() {
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        let msg = handle_mode_selection_keys(key);
        assert_eq!(msg, Some(Message::QuitApp));
    }

    #[test]
    fn test_review_key_ctrl_q_abandons() {
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        let msg = handle_review_keys(key);
        assert_eq!(msg, Some(Message::AbandonReviewSession));
    }

    #[test]
    fn test_profile_stats_key_ctrl_q_returns_menu() {
        let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        let state = create_test_app_state();
        let msg = handle_profile_stats_keys(key, &state);
        assert_eq!(msg, Some(Message::BackToMenu));
    }

    #[test]
    fn test_profile_key_a_shows_achievements() {
        let key = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Profile(crate::ui::state::ProfileData::default());
        let msg = handle_profile_stats_keys(key, &state);
        assert_eq!(msg, Some(Message::ShowAchievements));
    }

    #[test]
    fn test_statistics_key_a_shows_achievements() {
        let key = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Statistics(crate::ui::state::StatisticsData::default());
        let msg = handle_profile_stats_keys(key, &state);
        assert_eq!(msg, Some(Message::ShowAchievements));
    }

    #[test]
    fn test_achievements_key_p_shows_profile() {
        let key = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Achievements(crate::ui::state::AchievementsData::default());
        let msg = handle_profile_stats_keys(key, &state);
        assert_eq!(msg, Some(Message::ShowProfile));
    }

    #[test]
    fn test_achievements_key_s_shows_statistics() {
        let key = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Achievements(crate::ui::state::AchievementsData::default());
        let msg = handle_profile_stats_keys(key, &state);
        assert_eq!(msg, Some(Message::ShowStatistics));
    }

    #[test]
    fn test_achievements_key_m_returns_menu() {
        let key = KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Achievements(crate::ui::state::AchievementsData::default());
        let msg = handle_profile_stats_keys(key, &state);
        assert_eq!(msg, Some(Message::BackToMenu));
    }

    #[test]
    fn test_mode_selection_key_a_shows_achievements() {
        let key = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
        let msg = handle_mode_selection_keys(key);
        assert_eq!(msg, Some(Message::ShowAchievements));
    }

    #[test]
    fn test_menu_key_a_shows_achievements() {
        let key = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, Some(Message::ShowAchievements));
    }

    #[test]
    fn test_unknown_key_returns_none() {
        let key = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, None);
    }

    // Tests for Helix-style menu navigation, driven through the same path as the app:
    // key -> handle_menu_keys() -> Message -> update()
    mod menu_navigation_tests {
        use super::*;
        use crate::testing::update_executing_effects as update;
        use crate::testing::{ScenarioBuilder, test_app_state_with_scenarios};

        fn menu_state() -> AppState {
            let scenarios = (0..20)
                .map(|i| ScenarioBuilder::new().id(format!("s{i}")).build())
                .collect();
            let mut state = test_app_state_with_scenarios(scenarios);
            state.screen = TypedScreen::Menu(MenuData::default());
            state
        }

        fn press_key(state: &mut AppState, key: KeyEvent) -> Option<Message> {
            let msg = handle_menu_keys(key, state)?;
            update(state, msg.clone()).unwrap();
            Some(msg)
        }

        fn press(state: &mut AppState, keys: &str) {
            for c in keys.chars() {
                press_key(state, KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            }
        }

        fn selected(state: &AppState) -> usize {
            match &state.screen {
                TypedScreen::Menu(data) => data.selected_item,
                other => panic!("expected the menu, got {other:?}"),
            }
        }

        fn is_idle(state: &AppState) -> bool {
            matches!(&state.screen, TypedScreen::Menu(data) if data.input_state.state().is_base())
        }

        #[test]
        fn test_menu_j_and_k_move_one_item() {
            let mut state = menu_state();
            press(&mut state, "jj");
            assert_eq!(selected(&state), 2);
            press(&mut state, "k");
            assert_eq!(selected(&state), 1);
        }

        #[test]
        fn test_menu_gg_jumps_to_first() {
            let mut state = menu_state();
            press(&mut state, "5j");
            press(&mut state, "g");
            assert!(!is_idle(&state), "a lone g waits for the second g");
            press(&mut state, "g");
            assert_eq!(selected(&state), 0);
            assert!(is_idle(&state));
        }

        #[test]
        fn test_menu_shift_g_jumps_to_last() {
            let mut state = menu_state();
            press(&mut state, "G");
            // 20 scenarios plus the 4 fixed entries
            assert_eq!(selected(&state), 23);
        }

        #[test]
        fn test_menu_counted_moves() {
            let mut state = menu_state();
            press(&mut state, "5j");
            assert_eq!(selected(&state), 5);
            press(&mut state, "10k");
            assert_eq!(selected(&state), 0);
        }

        #[test]
        fn test_menu_counted_goto_jumps_to_line() {
            let mut state = menu_state();
            press(&mut state, "12G");
            assert_eq!(selected(&state), 11);
            press(&mut state, "3gg");
            assert_eq!(selected(&state), 2);
            assert!(is_idle(&state));
        }

        #[test]
        fn test_menu_count_then_find_resets_and_drops_the_key() {
            for keys in ["5f", "5i", "5/", "5m"] {
                let mut state = menu_state();
                press(&mut state, keys);
                assert!(is_idle(&state), "{keys} must leave the parser idle");
                assert_eq!(selected(&state), 0, "{keys} must not navigate");
                // The dropped key is not an action: still on the menu, and `j` is a plain move
                press(&mut state, "j");
                assert_eq!(selected(&state), 1, "{keys} must not poison the next key");
            }
        }

        #[test]
        fn test_menu_action_keys_are_ignored_while_a_count_is_pending() {
            let mut state = menu_state();
            press(&mut state, "5m");
            assert_matches!(state.screen, TypedScreen::Menu(_));
        }

        #[test]
        fn test_menu_escape_after_a_count_cancels_the_count_first() {
            let mut state = menu_state();
            press(&mut state, "5");
            assert!(!is_idle(&state));

            let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            press_key(&mut state, esc);
            assert!(is_idle(&state));
            assert_matches!(state.screen, TypedScreen::Menu(_));

            // The next Esc leaves the menu
            assert_eq!(
                handle_menu_keys(esc, &state),
                Some(Message::NavigateTo(NavTarget::ModeSelection))
            );
        }

        #[test]
        fn test_menu_arrow_keys_still_work() {
            let state = menu_state();

            let key_up = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
            assert_eq!(handle_menu_keys(key_up, &state), Some(Message::MenuUp));

            let key_down = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
            assert_eq!(handle_menu_keys(key_down, &state), Some(Message::MenuDown));
        }
    }

    // Unit tests for is_gameplay_insert_mode()
    mod is_gameplay_insert_mode_tests {
        use super::*;

        #[test]
        fn test_is_gameplay_insert_mode_on_menu_screen() {
            let mut state = create_test_app_state();
            state.screen = TypedScreen::Menu(MenuData::default());
            assert!(!is_gameplay_insert_mode(&state));
        }

        #[test]
        fn test_is_gameplay_insert_mode_on_task_screen_normal_mode() {
            let mut state = create_test_app_state();
            state.screen = TypedScreen::Task(TaskData::new(make_active_task_session()));

            // GameSession starts in Normal mode
            assert!(!is_gameplay_insert_mode(&state));
        }
    }

    /// #509: `?` reaches the buffer in Insert mode and every prompt / argument
    /// state instead of being intercepted as a screen-level key.
    mod question_mark_typing_tests {
        use super::*;
        use crate::grammar::commands::CMD_INSERT;
        use crate::helix::keys::InputState;

        fn question_mark_message(state: &AppState) -> Option<Message> {
            let key = KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE);
            handle_task_keys(key, state)
        }

        fn expected_question_mark(keys: GameplayKey) -> Message {
            Message::ExecuteCommand {
                keys,
                typed: Cow::Borrowed("?"),
            }
        }

        fn insert_mode_state() -> AppState {
            let mut state = create_test_app_state();
            let session = match make_active_task_session()
                .record_action(CMD_INSERT)
                .unwrap()
            {
                crate::game::SessionAfterAction::StillActive(session) => session,
                crate::game::SessionAfterAction::Completed(_) => unreachable!(),
            };
            state.screen = TypedScreen::Task(TaskData::new(session));
            state
        }

        #[test]
        fn test_question_mark_is_text_in_insert_mode() {
            let state = insert_mode_state();
            assert_eq!(
                question_mark_message(&state),
                Some(expected_question_mark(GameplayKey::Typed(Cow::Borrowed(
                    "?"
                ))))
            );
        }

        /// #614: Insert-mode text is never parsed as a canonical key, so characters
        /// outside the key vocabulary reach the simulator unchanged
        #[test]
        fn test_insert_mode_types_any_character_unchanged() {
            use crate::testing::update_executing_effects as update;

            let mut state = insert_mode_state();
            let text = " -<Aéå";
            for c in text.chars() {
                let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
                let message = handle_task_keys(key, &state).unwrap();
                assert_eq!(
                    message,
                    Message::ExecuteCommand {
                        keys: GameplayKey::Typed(Cow::Owned(c.to_string())),
                        typed: Cow::Owned(c.to_string()),
                    }
                );
                update(&mut state, message).unwrap();
            }
            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("expected Task screen");
            };
            assert_eq!(
                task_data.session.playable().current_content(),
                format!("{text}test")
            );
        }

        #[test]
        fn test_question_mark_reaches_pending_prompts_and_arguments() {
            for opening_keys in [":", "/", "s", "S", "f", "t", "r", "ms"] {
                let mut state = create_test_app_state();
                let mut task_data = TaskData::new(make_active_task_session());
                for c in opening_keys.chars() {
                    task_data
                        .input_state_mut()
                        .process_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
                }
                assert_ne!(*task_data.input_state().state(), InputState::Base);
                state.screen = TypedScreen::Task(task_data);
                assert_eq!(
                    question_mark_message(&state),
                    Some(expected_question_mark(GameplayKey::Keys(
                        crate::testing::keys("?")
                    ))),
                    "after {opening_keys}"
                );
            }
        }
    }

    /// #570: `Ctrl-c` never quits a gameplay screen; each input state follows Helix
    mod ctrl_c_tests {
        use super::*;
        use crate::grammar::commands::{CMD_ESCAPE, CMD_TOGGLE_COMMENTS};
        use crate::ui::key_dispatch::handle_key_event;

        fn ctrl_c() -> KeyEvent {
            KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)
        }

        fn task_state_after(opening_keys: &[KeyEvent]) -> AppState {
            let mut state = create_test_app_state();
            let mut task_data = TaskData::new(make_active_task_session());
            for key in opening_keys {
                task_data.input_state_mut().process_key(*key);
            }
            state.screen = TypedScreen::Task(task_data);
            state
        }

        fn plain(keys: &str) -> Vec<KeyEvent> {
            keys.chars()
                .map(|c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                .collect()
        }

        fn command(keys: &'static str) -> Message {
            Message::ExecuteCommand {
                keys: GameplayKey::Keys(crate::testing::keys(keys)),
                typed: Cow::Borrowed(keys),
            }
        }

        #[test]
        fn test_base_and_count_forward_ctrl_c_as_toggle_comments() {
            for opening in ["", "2"] {
                let state = task_state_after(&plain(opening));
                let message = handle_key_event(ctrl_c(), &state);
                assert_matches!(
                    &message,
                    Some(Message::ExecuteCommand { keys, .. }) if keys.as_str() == CMD_TOGGLE_COMMENTS,
                    "after {opening:?}: {message:?}"
                );
            }
        }

        #[test]
        fn test_argument_pending_states_take_ctrl_c_as_the_plain_char() {
            for opening in [
                "f", "t", "F", "T", "r", "ms", "md", "mr", "mi", "ma", "\"", "3f", "mra",
            ] {
                let state = task_state_after(&plain(opening));
                assert_eq!(
                    handle_key_event(ctrl_c(), &state),
                    Some(command("c")),
                    "after {opening:?}"
                );
            }
        }

        #[test]
        fn test_leader_and_prompt_states_cancel_on_ctrl_c() {
            for opening in [
                "g", "z", "m", "[", "]", "2g", ":", "/", "?", "s", "S", "K", "/a", ":w", "?a",
                "sa", "Sa", "Ka",
            ] {
                let state = task_state_after(&plain(opening));
                assert_eq!(
                    handle_key_event(ctrl_c(), &state),
                    Some(command(CMD_ESCAPE)),
                    "after {opening:?}"
                );
            }
            let alt_k = KeyEvent::new(KeyCode::Char('K'), KeyModifiers::ALT);
            let state = task_state_after(&[alt_k]);
            assert_eq!(
                handle_key_event(ctrl_c(), &state),
                Some(command(CMD_ESCAPE))
            );
        }

        fn press(state: &mut AppState, key: KeyEvent) {
            use crate::testing::update_executing_effects as update;
            if let Some(msg) = handle_key_event(key, state) {
                update(state, msg).unwrap();
            }
        }

        fn task_content(state: &AppState) -> String {
            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("expected Task screen");
            };
            task_data.session.playable().current_content()
        }

        fn task_mode(state: &AppState) -> crate::helix::simulator::ModeKind {
            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("expected Task screen");
            };
            task_data.session.playable().mode_kind()
        }

        fn fresh_task() -> AppState {
            task_state_after(&[])
        }

        /// A counted `Ctrl-c` toggles once (the count is ignored) and leaves the
        /// input state at its base
        #[test]
        fn test_counted_ctrl_c_toggles_once_and_returns_to_base() {
            let mut state = task_state_after(&plain("2"));
            press(&mut state, ctrl_c());
            assert_eq!(task_content(&state), "// test");
            assert!(gameplay_input_state(&state).is_some_and(|m| m.state().is_base()));
        }

        /// A typed prompt cancelled by `Ctrl-c` leaves the buffer untouched and
        /// the next key a plain command
        #[test]
        fn test_ctrl_c_cancels_a_typed_prompt_and_the_next_key_is_plain() {
            for opening in ["/a", ":w", "?a", "sa", "Ka"] {
                let mut state = task_state_after(&plain(opening));
                press(&mut state, ctrl_c());
                assert_eq!(task_content(&state), "test", "after {opening:?}");
                assert!(
                    gameplay_input_state(&state).is_some_and(|m| m.state().is_base()),
                    "after {opening:?}"
                );
                for key in plain("d") {
                    press(&mut state, key);
                }
                assert_eq!(task_content(&state), "est", "after {opening:?}");
            }
        }

        /// #599: hx inserts the character `c` for `Ctrl-c` in Insert mode and stays in it
        #[test]
        fn test_insert_mode_types_c_on_ctrl_c() {
            let mut state = fresh_task();
            for key in plain("i") {
                press(&mut state, key);
            }
            press(&mut state, ctrl_c());
            assert_eq!(task_content(&state), "ctest");
            assert_eq!(task_mode(&state), crate::helix::simulator::ModeKind::Insert);
        }

        /// #599: a selected register awaiting a command forwards `Ctrl-c`
        /// (`toggle_comments`) and drops the register
        #[test]
        fn test_register_op_pending_forwards_ctrl_c_and_drops_the_register() {
            let state = task_state_after(&plain("\"a"));
            let message = handle_key_event(ctrl_c(), &state);
            assert_matches!(
                &message,
                Some(Message::ExecuteCommand { keys, .. }) if keys.as_str() == CMD_TOGGLE_COMMENTS,
                "{message:?}"
            );

            let mut state = task_state_after(&plain("\"a"));
            press(&mut state, ctrl_c());
            assert_eq!(task_content(&state), "// test");
            assert!(gameplay_input_state(&state).is_some_and(|m| m.state().is_base()));
        }

        /// #610: a Ctrl key after `"a` runs its own command, never `"ad`
        #[test]
        fn test_register_op_pending_ctrl_d_scrolls_instead_of_deleting() {
            let mut state = task_state_after(&plain("\"a"));
            press(
                &mut state,
                KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL),
            );
            assert_eq!(task_content(&state), "test");
            assert!(gameplay_input_state(&state).is_some_and(|m| m.state().is_base()));
        }

        /// #599: in Select mode `Ctrl-c` toggles comments and returns to Normal mode
        #[test]
        fn test_select_mode_ctrl_c_toggles_comments_and_leaves_select_mode() {
            let mut state = fresh_task();
            for key in plain("v") {
                press(&mut state, key);
            }
            assert_eq!(task_mode(&state), crate::helix::simulator::ModeKind::Select);
            press(&mut state, ctrl_c());
            assert_eq!(task_content(&state), "// test");
            assert_eq!(task_mode(&state), crate::helix::simulator::ModeKind::Normal);
        }

        /// #616: `Ctrl-c` is forwarded while Playing and quits in every non-editing state
        #[test]
        fn test_minigame_forwards_ctrl_c_while_playing_and_quits_otherwise() {
            use crate::minigame::MiniGameSession;
            use crate::testing::{ScenarioBuilder, update_executing_effects as update};
            use crate::ui::state::MiniGameData;

            type Setup = fn(&mut MiniGameSession);
            let cases: [(&str, Setup, bool); 4] = [
                ("countdown", |_| {}, false),
                (
                    "playing",
                    |session| {
                        for _ in 0..4 {
                            session.tick_countdown();
                        }
                    },
                    true,
                ),
                (
                    "paused",
                    |session| {
                        for _ in 0..4 {
                            session.tick_countdown();
                        }
                        session.pause();
                    },
                    false,
                ),
                (
                    "game over",
                    |session| session.end_session_on_timeout(),
                    false,
                ),
            ];
            for (name, setup, forwarded) in cases {
                let scenario = ScenarioBuilder::new().id("s1").build();
                let mut session = MiniGameSession::new(vec![scenario], None);
                session.start();
                setup(&mut session);
                let mut state = create_test_app_state();
                state.screen = TypedScreen::MiniGame(MiniGameData::new(session));
                let message = handle_key_event(ctrl_c(), &state);
                if forwarded {
                    assert_matches!(
                        &message,
                        Some(Message::MiniGameCommand { keys, .. }) if keys.as_str() == CMD_TOGGLE_COMMENTS,
                        "{name}: {message:?}"
                    );
                } else {
                    assert_eq!(message, Some(Message::QuitApp), "{name}");
                    update(&mut state, Message::QuitApp).unwrap();
                    assert!(!state.ui.running, "{name}");
                }
            }
        }

        #[test]
        fn test_non_gameplay_screens_keep_ctrl_c_as_quit() {
            let mut state = create_test_app_state();
            state.screen = TypedScreen::Menu(MenuData::default());
            assert_eq!(handle_key_event(ctrl_c(), &state), Some(Message::QuitApp));
        }
    }

    // Regression tests for the hint-panel Escape interaction fixed alongside #283:
    // Escape must exit Insert mode before it dismisses the hint panel.
    mod task_keys_hint_panel_escape_tests {
        use super::*;
        use crate::grammar::commands::CMD_INSERT;

        #[test]
        fn test_escape_exits_insert_mode_even_with_hint_panel_open() {
            let mut state = create_test_app_state();
            let session = make_active_task_session();
            let session = match session.record_action(CMD_INSERT).unwrap() {
                crate::game::SessionAfterAction::StillActive(session) => session,
                crate::game::SessionAfterAction::Completed(_) => {
                    panic!("entering insert mode should not complete the scenario")
                }
            };
            assert!(session.is_insert_mode());

            let mut task_data = TaskData::new(session);
            task_data.hint = crate::ui::state::HintPanel::Shown("hint".to_string());
            state.screen = TypedScreen::Task(task_data);

            let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            let msg = handle_task_keys(key, &state);

            // Escape should exit Insert mode (gameplay Escape), not dismiss the hint panel.
            assert_eq!(
                msg,
                Some(Message::ExecuteCommand {
                    keys: GameplayKey::Typed(Cow::Borrowed(crate::grammar::commands::CMD_ESCAPE)),
                    typed: Cow::Borrowed(crate::grammar::commands::CMD_ESCAPE),
                })
            );
        }

        #[test]
        fn test_escape_dismisses_hint_panel_in_normal_mode() {
            let mut state = create_test_app_state();
            let mut task_data = TaskData::new(make_active_task_session());
            task_data.hint = crate::ui::state::HintPanel::Shown("hint".to_string());
            state.screen = TypedScreen::Task(task_data);

            let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            let msg = handle_task_keys(key, &state);

            assert_eq!(msg, Some(Message::ShowHint));
        }
    }

    // Unit tests for handle_task_special_keys()
    mod handle_task_special_keys_tests {
        use super::*;

        #[test]
        fn test_handle_task_special_keys_f1() {
            let key = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);
            assert_eq!(handle_task_special_keys(key), Some(Message::ShowHint));
        }

        #[test]
        fn test_handle_task_special_keys_ignore_printable_question_marks() {
            for modifiers in [KeyModifiers::NONE, KeyModifiers::SHIFT] {
                for c in ['?', '/'] {
                    let key = KeyEvent::new(KeyCode::Char(c), modifiers);
                    assert_eq!(handle_task_special_keys(key), None, "{c} {modifiers:?}");
                }
            }
        }

        #[test]
        fn test_handle_task_special_keys_ctrl_q() {
            let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
            assert_eq!(
                handle_task_special_keys(key),
                Some(Message::AbandonScenario)
            );
        }

        #[test]
        fn test_handle_task_special_keys_regular_key() {
            let key = KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE);
            assert_eq!(handle_task_special_keys(key), None);
        }

        #[test]
        fn test_handle_task_special_keys_escape() {
            let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            assert_eq!(handle_task_special_keys(key), None);
        }
    }

    // Test for Esc key in handle_mode_selection_keys()
    #[test]
    fn test_mode_selection_key_esc_goes_back() {
        let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        let msg = handle_mode_selection_keys(key);
        assert_eq!(msg, Some(Message::ModeSelectionBack));
    }

    // CR-002: Test for 'M' key in handle_mode_selection_keys()
    #[test]
    fn test_mode_selection_key_m_toggles_sound() {
        let key = KeyEvent::new(KeyCode::Char('M'), KeyModifiers::NONE);
        let msg = handle_mode_selection_keys(key);
        assert_eq!(msg, Some(Message::ToggleSound));
    }

    // CR-003: Test for 'M' key in handle_menu_keys()
    #[test]
    fn test_menu_key_m_toggles_sound() {
        let key = KeyEvent::new(KeyCode::Char('M'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, Some(Message::ToggleSound));
    }

    // Issue #138 Phase 5: Test for 'f' key in handle_menu_keys()
    #[test]
    fn test_menu_key_f_shows_category_filters() {
        let key = KeyEvent::new(KeyCode::Char('f'), KeyModifiers::NONE);
        let mut state = create_test_app_state();
        state.screen = TypedScreen::Menu(MenuData::default());
        let msg = handle_menu_keys(key, &state);
        assert_eq!(msg, Some(Message::ShowCategoryFilters));
    }

    // CR-004: Test for 'M' key in handle_results_keys()
    #[test]
    fn test_results_key_m_toggles_sound() {
        let key = KeyEvent::new(KeyCode::Char('M'), KeyModifiers::NONE);
        let msg = handle_results_keys(key);
        assert_eq!(msg, Some(Message::ToggleSound));
    }

    // CR-005: Test for 'M' key in handle_profile_stats_keys()
    #[test]
    fn test_profile_stats_key_m_toggles_sound() {
        let key = KeyEvent::new(KeyCode::Char('M'), KeyModifiers::NONE);
        let state = create_test_app_state();
        let msg = handle_profile_stats_keys(key, &state);
        assert_eq!(msg, Some(Message::ToggleSound));
    }

    // CR-006: Test for 'M' key in handle_minigame_keys() when paused
    #[test]
    fn test_minigame_key_m_toggles_sound_when_paused() {
        use crate::config::Difficulty;
        use crate::minigame::MiniGameSession;
        use crate::testing::ScenarioBuilder;
        use crate::ui::state::MiniGameData;

        let mut state = create_test_app_state();

        // Create minimal scenario for minigame session
        let scenario = ScenarioBuilder::new()
            .id("test_minigame")
            .difficulty(Difficulty::Beginner)
            .build();

        let scenarios = vec![scenario];

        // Create and pause the minigame session
        let mut session = MiniGameSession::new(scenarios, None);
        session.start();
        // Complete countdown to get to Playing state
        session.tick_countdown();
        session.tick_countdown();
        session.tick_countdown();
        // Pause the game
        session.pause();

        // Set the session in game state
        state.screen = TypedScreen::MiniGame(MiniGameData::new(session));

        // Test that 'M' key returns ToggleSound when paused
        let key = KeyEvent::new(KeyCode::Char('M'), KeyModifiers::NONE);
        let msg = handle_minigame_keys(key, &state);
        assert_eq!(msg, Some(Message::ToggleSound));
    }

    /// Keys of a pending argument or prompt, as `crossterm` reports them.
    mod pending_key_tests {
        use super::*;
        use crate::testing::update_executing_effects as update;

        const ALT_GR: KeyModifiers = KeyModifiers::CONTROL.union(KeyModifiers::ALT);

        /// A task with the state machine left pending by `keys`, arrow keys enabled.
        fn pending(keys: &str) -> AppState {
            let mut state = create_test_app_state();
            state.config.persistent.enable_arrow_keys_in_normal_mode = true;
            state.screen = TypedScreen::Task(TaskData::new(make_active_task_session()));
            for c in keys.chars() {
                let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
                let message = handle_task_keys(key, &state).unwrap();
                update(&mut state, message).unwrap();
            }
            state
        }

        /// The keys the state machine receives for a press.
        fn sent(state: &AppState, code: KeyCode, modifiers: KeyModifiers) -> Option<String> {
            match handle_task_keys(KeyEvent::new(code, modifiers), state)? {
                Message::ExecuteCommand { keys, .. } => Some(keys.as_str().to_owned()),
                other => panic!("unexpected message {other:?}"),
            }
        }

        #[test]
        fn alt_gr_and_other_chords_are_character_arguments() {
            for keys in ["f", "r", "ms", "\""] {
                let state = pending(keys);
                for modifiers in [ALT_GR, KeyModifiers::ALT, KeyModifiers::CONTROL] {
                    assert_eq!(
                        sent(&state, KeyCode::Char('{'), modifiers).as_deref(),
                        Some("{"),
                        "{keys:?} {modifiers:?}"
                    );
                }
            }
        }

        #[test]
        fn tab_and_enter_are_arguments_and_other_keys_escape() {
            let state = pending("f");

            for (code, expected) in [
                (KeyCode::Tab, "Tab"),
                (KeyCode::Enter, "Enter"),
                (KeyCode::Left, "Escape"),
                (KeyCode::Home, "Escape"),
            ] {
                assert_eq!(
                    sent(&state, code, KeyModifiers::NONE).as_deref(),
                    Some(expected),
                    "{code:?}"
                );
            }
        }

        #[test]
        fn a_prompt_takes_alt_gr_text_and_ignores_chords_and_arrows_stay_named() {
            for keys in ["s", ":"] {
                let state = pending(keys);

                assert_eq!(
                    sent(&state, KeyCode::Char('@'), ALT_GR).as_deref(),
                    Some("@")
                );
                assert_eq!(
                    sent(&state, KeyCode::Char('x'), KeyModifiers::ALT),
                    None,
                    "{keys:?}"
                );
                assert_eq!(
                    sent(&state, KeyCode::Left, KeyModifiers::NONE).as_deref(),
                    Some("Left"),
                    "{keys:?}"
                );
            }
        }
    }

    // Unit tests for arrow-key handling in gameplay input
    mod arrow_key_tests {
        use super::*;

        #[test]
        fn test_map_arrow_to_movement() {
            use crate::grammar::commands::{
                CMD_MOVE_DOWN, CMD_MOVE_LEFT, CMD_MOVE_RIGHT, CMD_MOVE_UP,
            };

            let command = |code| {
                arrow_movement(code)
                    .and_then(CanonicalKeys::from_event)
                    .map(|keys| keys.as_str().to_owned())
            };
            assert_eq!(command(KeyCode::Left).as_deref(), Some(CMD_MOVE_LEFT));
            assert_eq!(command(KeyCode::Right).as_deref(), Some(CMD_MOVE_RIGHT));
            assert_eq!(command(KeyCode::Up).as_deref(), Some(CMD_MOVE_UP));
            assert_eq!(command(KeyCode::Down).as_deref(), Some(CMD_MOVE_DOWN));
            assert_eq!(command(KeyCode::Char('h')), None);
        }

        #[test]
        fn test_arrow_keys_ignored_by_default() {
            use crate::config::{ScenarioMetadata, ScoringConfig, Setup, Solution, TargetState};
            use crate::ui::state::{ConfigState, screen::TaskData};

            let mut state = create_test_app_state();
            state.config = ConfigState::default(); // enable_arrow_keys_in_normal_mode = false

            // Create a simple scenario
            let scenario = Scenario {
                id: sid("test"),
                name: "Test".to_string(),
                description: "Test scenario".to_string(),
                setup: Setup {
                    file_content: "test".to_string(),
                    language: None,
                    cursor: crate::testing::point(0, 0),
                },
                target: TargetState {
                    file_content: "test2".to_string(),
                    cursor: crate::testing::point(0, 0),
                },
                solution: Solution {
                    commands: vec!["x".to_string()],
                    description: "Delete char".to_string(),
                },
                scoring: ScoringConfig {
                    optimal_count: std::num::NonZeroUsize::new(1).unwrap(),
                    max_points: 100,
                    tolerance: 0,
                },
                hints: vec![],
                metadata: ScenarioMetadata::default(),
            };

            let session = GameSession::new(scenario).unwrap();
            state.screen = TypedScreen::Task(TaskData::new(session));

            // Arrow keys should be converted to "Left"/"Right" strings, not movement commands
            let left_key = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
            let result = handle_gameplay_input(left_key, &state, |keys, typed| {
                Message::ExecuteCommand { keys, typed }
            });

            // Should return "Left" string, not "h" command
            match result {
                Some(Message::ExecuteCommand { keys, .. }) => {
                    assert_eq!(keys.as_str(), "Left");
                }
                _ => panic!("Expected ExecuteCommand with 'Left'"),
            }
        }

        #[test]
        fn test_arrow_keys_mapped_when_enabled() {
            use crate::config::{ScenarioMetadata, ScoringConfig, Setup, Solution, TargetState};
            use crate::grammar::commands::{
                CMD_MOVE_DOWN, CMD_MOVE_LEFT, CMD_MOVE_RIGHT, CMD_MOVE_UP,
            };
            use crate::ui::state::screen::TaskData;

            let mut state = create_test_app_state();
            state.config.persistent.enable_arrow_keys_in_normal_mode = true;

            // Create a simple scenario
            let scenario = Scenario {
                id: sid("test"),
                name: "Test".to_string(),
                description: "Test scenario".to_string(),
                setup: Setup {
                    file_content: "test".to_string(),
                    language: None,
                    cursor: crate::testing::point(0, 0),
                },
                target: TargetState {
                    file_content: "test2".to_string(),
                    cursor: crate::testing::point(0, 0),
                },
                solution: Solution {
                    commands: vec!["x".to_string()],
                    description: "Delete char".to_string(),
                },
                scoring: ScoringConfig {
                    optimal_count: std::num::NonZeroUsize::new(1).unwrap(),
                    max_points: 100,
                    tolerance: 0,
                },
                hints: vec![],
                metadata: ScenarioMetadata::default(),
            };

            let session = GameSession::new(scenario).unwrap();
            state.screen = TypedScreen::Task(TaskData::new(session));

            // Arrow keys should be mapped to movement commands
            let left_key = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
            let result = handle_gameplay_input(left_key, &state, |keys, typed| {
                Message::ExecuteCommand { keys, typed }
            });
            match result {
                Some(Message::ExecuteCommand { keys, .. }) => {
                    assert_eq!(keys.as_str(), CMD_MOVE_LEFT);
                }
                _ => panic!("Expected ExecuteCommand with CMD_MOVE_LEFT"),
            }

            let right_key = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
            let result = handle_gameplay_input(right_key, &state, |keys, typed| {
                Message::ExecuteCommand { keys, typed }
            });
            match result {
                Some(Message::ExecuteCommand { keys, .. }) => {
                    assert_eq!(keys.as_str(), CMD_MOVE_RIGHT);
                }
                _ => panic!("Expected ExecuteCommand with CMD_MOVE_RIGHT"),
            }

            let up_key = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
            let result = handle_gameplay_input(up_key, &state, |keys, typed| {
                Message::ExecuteCommand { keys, typed }
            });
            match result {
                Some(Message::ExecuteCommand { keys, .. }) => {
                    assert_eq!(keys.as_str(), CMD_MOVE_UP);
                }
                _ => panic!("Expected ExecuteCommand with CMD_MOVE_UP"),
            }

            let down_key = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
            let result = handle_gameplay_input(down_key, &state, |keys, typed| {
                Message::ExecuteCommand { keys, typed }
            });
            match result {
                Some(Message::ExecuteCommand { keys, .. }) => {
                    assert_eq!(keys.as_str(), CMD_MOVE_DOWN);
                }
                _ => panic!("Expected ExecuteCommand with CMD_MOVE_DOWN"),
            }
        }

        #[test]
        fn test_mapped_arrow_keys_record_the_typed_arrow_not_the_movement_letter() {
            use crate::grammar::commands::{
                CMD_MOVE_DOWN, CMD_MOVE_LEFT, CMD_MOVE_RIGHT, CMD_MOVE_UP,
            };
            use crate::testing::default_test_scenario;
            use crate::ui::state::screen::TaskData;

            let mut state = create_test_app_state();
            state.config.persistent.enable_arrow_keys_in_normal_mode = true;
            let session = GameSession::new(default_test_scenario()).unwrap();
            state.screen = TypedScreen::Task(TaskData::new(session));

            for (code, label, movement) in [
                (KeyCode::Left, "Left", CMD_MOVE_LEFT),
                (KeyCode::Right, "Right", CMD_MOVE_RIGHT),
                (KeyCode::Up, "Up", CMD_MOVE_UP),
                (KeyCode::Down, "Down", CMD_MOVE_DOWN),
            ] {
                let key = KeyEvent::new(code, KeyModifiers::NONE);
                let result = handle_gameplay_input(key, &state, |keys, typed| {
                    Message::ExecuteCommand { keys, typed }
                });
                match result {
                    Some(Message::ExecuteCommand { keys, typed }) => {
                        assert_eq!(typed, label);
                        assert_eq!(keys.as_str(), movement);
                    }
                    other => panic!("expected ExecuteCommand, got {other:?}"),
                }
            }
        }

        #[test]
        fn test_arrow_keys_with_modifiers_not_mapped() {
            use crate::config::{ScenarioMetadata, ScoringConfig, Setup, Solution, TargetState};
            use crate::ui::state::screen::TaskData;

            let mut state = create_test_app_state();
            state.config.persistent.enable_arrow_keys_in_normal_mode = true;

            // Create a simple scenario
            let scenario = Scenario {
                id: sid("test"),
                name: "Test".to_string(),
                description: "Test scenario".to_string(),
                setup: Setup {
                    file_content: "test".to_string(),
                    language: None,
                    cursor: crate::testing::point(0, 0),
                },
                target: TargetState {
                    file_content: "test2".to_string(),
                    cursor: crate::testing::point(0, 0),
                },
                solution: Solution {
                    commands: vec!["x".to_string()],
                    description: "Delete char".to_string(),
                },
                scoring: ScoringConfig {
                    optimal_count: std::num::NonZeroUsize::new(1).unwrap(),
                    max_points: 100,
                    tolerance: 0,
                },
                hints: vec![],
                metadata: ScenarioMetadata::default(),
            };

            let session = GameSession::new(scenario).unwrap();
            state.screen = TypedScreen::Task(TaskData::new(session));

            // Arrow keys with modifiers should NOT be mapped (should use normal handler)
            let ctrl_left = KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL);
            let result = handle_gameplay_input(ctrl_left, &state, |keys, typed| {
                Message::ExecuteCommand { keys, typed }
            });
            // Should return "Left" string, not "h" command
            match result {
                Some(Message::ExecuteCommand { keys, .. }) => {
                    assert_eq!(keys.as_str(), "Left");
                }
                _ => panic!("Expected ExecuteCommand with 'Left' for Ctrl+Left"),
            }

            let alt_up = KeyEvent::new(KeyCode::Up, KeyModifiers::ALT);
            let result = handle_gameplay_input(alt_up, &state, |keys, typed| {
                Message::ExecuteCommand { keys, typed }
            });
            match result {
                Some(Message::ExecuteCommand { keys, .. }) => {
                    assert_eq!(keys.as_str(), "Up");
                }
                _ => panic!("Expected ExecuteCommand with 'Up' for Alt+Up"),
            }

            // Test with Shift modifier
            let shift_right = KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT);
            let result = handle_gameplay_input(shift_right, &state, |keys, typed| {
                Message::ExecuteCommand { keys, typed }
            });
            match result {
                Some(Message::ExecuteCommand { keys, .. }) => {
                    assert_eq!(keys.as_str(), "Right");
                }
                _ => panic!("Expected ExecuteCommand with 'Right' for Shift+Right"),
            }
        }
    }

    mod handle_category_filters_keys_tests {
        use super::*;

        #[test]
        fn test_j_moves_down() {
            let key = KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE);
            assert_eq!(
                handle_category_filters_keys(key),
                Some(Message::CategoryFilterDown)
            );
        }

        #[test]
        fn test_down_arrow_moves_down() {
            let key = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
            assert_eq!(
                handle_category_filters_keys(key),
                Some(Message::CategoryFilterDown)
            );
        }

        #[test]
        fn test_k_moves_up() {
            let key = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE);
            assert_eq!(
                handle_category_filters_keys(key),
                Some(Message::CategoryFilterUp)
            );
        }

        #[test]
        fn test_up_arrow_moves_up() {
            let key = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
            assert_eq!(
                handle_category_filters_keys(key),
                Some(Message::CategoryFilterUp)
            );
        }

        #[test]
        fn test_space_toggles() {
            let key = KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE);
            assert_eq!(
                handle_category_filters_keys(key),
                Some(Message::CategoryFilterToggle)
            );
        }

        #[test]
        fn test_enter_toggles() {
            let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
            assert_eq!(
                handle_category_filters_keys(key),
                Some(Message::CategoryFilterToggle)
            );
        }

        #[test]
        fn test_a_selects_all() {
            let key = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
            assert_eq!(
                handle_category_filters_keys(key),
                Some(Message::CategoryFilterSelectAll)
            );
        }

        #[test]
        fn test_esc_returns_to_menu() {
            let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            assert_eq!(handle_category_filters_keys(key), Some(Message::BackToMenu));
        }

        #[test]
        fn test_q_returns_to_menu() {
            let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
            assert_eq!(handle_category_filters_keys(key), Some(Message::BackToMenu));
        }

        #[test]
        fn test_ctrl_q_returns_to_menu() {
            let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
            assert_eq!(handle_category_filters_keys(key), Some(Message::BackToMenu));
        }

        #[test]
        fn test_unknown_key_returns_none() {
            let key = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
            assert_eq!(handle_category_filters_keys(key), None);
        }
    }

    mod handle_end_game_summary_keys_tests {
        use super::*;

        #[test]
        fn test_r_starts_review_session() {
            let key = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE);
            assert_eq!(
                handle_end_game_summary_keys(key),
                Some(Message::StartReviewSession)
            );
        }

        #[test]
        fn test_a_selects_arcade_mode() {
            let key = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
            assert_eq!(
                handle_end_game_summary_keys(key),
                Some(Message::SelectArcadeMode)
            );
        }

        #[test]
        fn test_l_navigates_to_main_menu() {
            let key = KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE);
            assert_eq!(
                handle_end_game_summary_keys(key),
                Some(Message::NavigateTo(NavTarget::MainMenu))
            );
        }

        #[test]
        fn test_m_returns_to_menu() {
            let key = KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE);
            assert_eq!(handle_end_game_summary_keys(key), Some(Message::BackToMenu));
        }

        #[test]
        fn test_esc_returns_to_menu() {
            let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            assert_eq!(handle_end_game_summary_keys(key), Some(Message::BackToMenu));
        }

        #[test]
        fn test_q_quits() {
            let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE);
            assert_eq!(handle_end_game_summary_keys(key), Some(Message::QuitApp));
        }

        #[test]
        fn test_ctrl_q_returns_to_menu() {
            let key = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
            assert_eq!(handle_end_game_summary_keys(key), Some(Message::BackToMenu));
        }

        #[test]
        fn test_shift_m_toggles_sound() {
            let key = KeyEvent::new(KeyCode::Char('M'), KeyModifiers::NONE);
            assert_eq!(
                handle_end_game_summary_keys(key),
                Some(Message::ToggleSound)
            );
        }

        #[test]
        fn test_p_is_not_bound() {
            // No re-entry from this screen via Profile - see the function's doc comment.
            let key = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE);
            assert_eq!(handle_end_game_summary_keys(key), None);
        }

        #[test]
        fn test_unknown_key_returns_none() {
            let key = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
            assert_eq!(handle_end_game_summary_keys(key), None);
        }
    }

    // Arcade Esc-routing tests (S4a): Esc must cancel a pending prefix
    // state instead of pausing, and must still pause when nothing is
    // pending (the pre-existing behavior for every other state).
    mod minigame_esc_routing_tests {
        use super::*;
        use crate::config::Difficulty;
        use crate::minigame::MiniGameSession;
        use crate::testing::ScenarioBuilder;
        use crate::ui::state::{InputStateAccess, MiniGameData};

        fn playing_minigame_state() -> AppState {
            let mut state = create_test_app_state();

            let scenario = ScenarioBuilder::new()
                .id("test_minigame")
                .difficulty(Difficulty::Beginner)
                .build();
            let mut session = MiniGameSession::new(vec![scenario], None);
            session.start();
            session.tick_countdown();
            session.tick_countdown();
            session.tick_countdown();
            assert!(session.state().is_playing());

            state.screen = TypedScreen::MiniGame(MiniGameData::new(session));
            state
        }

        #[test]
        fn esc_with_no_pending_state_pauses() {
            let state = playing_minigame_state();
            let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            assert_eq!(
                handle_minigame_keys(key, &state),
                Some(Message::PauseMiniGame)
            );
        }

        #[test]
        fn esc_with_pending_count_cancels_instead_of_pausing() {
            let mut state = playing_minigame_state();
            if let TypedScreen::MiniGame(data) = &mut state.screen {
                let result = data
                    .input_state_mut()
                    .process_key(KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE));
                assert_matches!(result, crate::helix::keys::HandlerResult::Transition(_));
                assert!(data.input_state().is_prefix_state());
            }

            let esc_msg =
                handle_minigame_keys(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &state);
            // Esc while a count is pending must route through the state
            // machine (Cancel), not pause the game.
            assert_matches!(
                esc_msg,
                Some(Message::MiniGameCommand { .. }),
                "expected Esc to route as a MiniGameCommand (cancel) while a prefix state is pending, got {:?}",
                esc_msg
            );
        }

        #[test]
        fn esc_with_pending_register_cancels_instead_of_pausing() {
            let mut state = playing_minigame_state();
            if let TypedScreen::MiniGame(data) = &mut state.screen {
                data.input_state_mut()
                    .process_key(KeyEvent::new(KeyCode::Char('"'), KeyModifiers::NONE));
                assert!(data.input_state().is_prefix_state());
            }

            let esc_msg =
                handle_minigame_keys(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &state);
            assert_matches!(
                esc_msg,
                Some(Message::MiniGameCommand { .. }),
                "expected Esc to route as a MiniGameCommand (cancel) while RegisterPending, got {:?}",
                esc_msg
            );
        }
    }

    /// Regression tests for the S1 review finding: a multi-token keymap
    /// remap (e.g. `G = "goto_last_line"` -> canonical `"ge"`) looked up
    /// while the real `InputState` is `CountPending`/`RegisterOpPending`
    /// (not literally `Base`) must fall through to the stock key instead
    /// of reaching `InputStateMachine::apply_canonical_expansion`, whose
    /// `debug_assert!(is_base())` would otherwise panic in a debug build.
    /// `key_context()` maps both those states to the same `KeyContext::Base`
    /// *lookup table* as literal `Base`, which is correct for single-token
    /// translations but not for multi-token ones (see `handlers.rs`'s
    /// `handle_gameplay_input` doc comment on the guard this exercises).
    mod multi_token_remap_outside_base_tests {
        use super::*;
        use crate::input::keymap::resolve_str;
        use crate::testing::update_executing_effects as update;
        use crate::ui::state::{ConfigState, TaskData};

        /// A task-screen `AppState` with a keymap overlay remapping `G` to
        /// `goto_last_line` (canonical `"ge"`, 2 tokens) at the top level.
        fn state_with_multi_token_remap() -> AppState {
            let (keymap, report) = resolve_str(
                r#"
                [keys.normal]
                G = "goto_last_line"
                "#,
            )
            .unwrap();
            assert_eq!(report.applied, 1);
            assert!(!keymap.is_empty());

            let mut state = AppState::with_config(
                vec![],
                crate::gamification::UserProfile::new(),
                crate::gamification::ProfileStorage::for_test(),
                crate::learning::PerformanceTracker::new(),
                ConfigState {
                    keymap,
                    ..ConfigState::default()
                },
            );
            state.screen = TypedScreen::Task(TaskData::new(make_active_task_session()));
            state
        }

        fn press(state: &mut AppState, key: KeyEvent) {
            if let Some(msg) = handle_task_keys(key, state) {
                update(state, msg).unwrap();
            }
        }

        fn action_count(state: &AppState) -> usize {
            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("expected Task screen");
            };
            task_data.session.playable().action_count()
        }

        fn input_state(state: &AppState) -> crate::helix::keys::InputState {
            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("expected Task screen");
            };
            task_data.input_state().state().clone()
        }

        /// Sanity check: outside of `CountPending`, the remap does resolve
        /// to its multi-token canonical, proving the fixture overlay works.
        #[test]
        fn multi_token_remap_resolves_from_base() {
            let state = state_with_multi_token_remap();
            let msg = handle_task_keys(
                KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT),
                &state,
            )
            .unwrap();
            match msg {
                Message::ExecuteCommand { keys, .. } => {
                    assert_eq!(keys, GameplayKey::Keys(crate::testing::keys("ge")));
                }
                other => panic!("expected ExecuteCommand, got {other:?}"),
            }
        }

        #[test]
        fn count_then_multi_token_remap_does_not_panic_and_falls_through() {
            let mut state = state_with_multi_token_remap();

            press(
                &mut state,
                KeyEvent::new(KeyCode::Char('3'), KeyModifiers::NONE),
            );
            assert_matches!(
                input_state(&state),
                crate::helix::keys::InputState::CountPending { .. }
            );

            // Must not panic (this is the regression under test) and must
            // fall through to the stock key: "3" + "G" is the counted
            // goto-line command (#493), executed once.
            press(
                &mut state,
                KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT),
            );

            assert!(input_state(&state).is_base());
            assert_eq!(action_count(&state), 1);
        }

        #[test]
        fn register_op_then_multi_token_remap_does_not_panic_and_cancels() {
            let mut state = state_with_multi_token_remap();

            press(
                &mut state,
                KeyEvent::new(KeyCode::Char('"'), KeyModifiers::NONE),
            );
            press(
                &mut state,
                KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE),
            );
            assert_matches!(
                input_state(&state),
                crate::helix::keys::InputState::RegisterOpPending { register, .. }
                    if register == crate::helix::Register::from('a')
            );

            // Must not panic and must fall through to the stock key, which
            // RegisterOpPending cancels on (only y/p/P/R/d/c are recognized ops).
            press(
                &mut state,
                KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT),
            );

            assert!(input_state(&state).is_base());
            assert_eq!(action_count(&state), 0);
        }
    }

    /// #592: `Ctrl-r` is redo on the task screen, not a dropped key.
    mod redo_key_tests {
        use super::*;
        use crate::testing::update_executing_effects as update;
        use crate::ui::key_dispatch::handle_key_event;

        fn press(state: &mut AppState, key: KeyEvent) {
            if let Some(msg) = handle_key_event(key, state) {
                update(state, msg).unwrap();
            }
        }

        fn content(state: &AppState) -> String {
            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("expected Task screen");
            };
            task_data.session.playable().current_content()
        }

        #[test]
        fn ctrl_r_redoes_an_undone_edit_through_the_key_dispatch() {
            let mut state = create_test_app_state();
            state.screen = TypedScreen::Task(TaskData::new(make_active_task_session()));
            let plain = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);

            press(&mut state, plain('x'));
            press(&mut state, plain('d'));
            let edited = content(&state);
            assert_ne!(edited, "test");

            press(&mut state, plain('u'));
            assert_eq!(content(&state), "test");

            press(
                &mut state,
                KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
            );
            assert_eq!(content(&state), edited);
        }

        #[test]
        fn ctrl_r_redoes_an_undone_edit_in_the_arcade() {
            use crate::game::PlayableScenario;
            use crate::minigame::MiniGameSession;
            use crate::testing::ScenarioBuilder;
            use crate::ui::state::MiniGameData;

            let scenario = ScenarioBuilder::new()
                .id("s1")
                .setup_content("test")
                .build();
            let mut session = MiniGameSession::new(vec![scenario], None);
            session.start();
            for _ in 0..4 {
                session.tick_countdown();
            }
            let mut state = create_test_app_state();
            state.screen = TypedScreen::MiniGame(MiniGameData::new(session));
            let arcade_content = |state: &AppState| {
                state
                    .minigame_session()
                    .and_then(crate::minigame::MiniGameSession::current_scenario)
                    .map(PlayableScenario::current_content)
                    .expect("an active arcade scenario")
            };
            let plain = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);

            press(&mut state, plain('x'));
            press(&mut state, plain('d'));
            let edited = arcade_content(&state);
            assert_ne!(edited, "test");

            press(&mut state, plain('u'));
            assert_eq!(arcade_content(&state), "test");

            press(
                &mut state,
                KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
            );
            assert_eq!(arcade_content(&state), edited);
        }
    }

    /// #778: a character argument or prompt text is the typed character, not a command chord.
    mod literal_argument_tests {
        use super::*;
        use crate::testing::update_executing_effects as update;

        fn typed(keys: &[(char, KeyModifiers)]) -> AppState {
            let mut state = create_test_app_state();
            state.screen = TypedScreen::Task(TaskData::new(make_active_task_session()));
            for &(c, modifiers) in keys {
                let key = KeyEvent::new(KeyCode::Char(c), modifiers);
                if let Some(msg) = handle_task_keys(key, &state) {
                    update(&mut state, msg).unwrap();
                }
            }
            state
        }

        fn task(state: &AppState) -> &TaskData {
            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("expected Task screen");
            };
            task_data
        }

        fn content(state: &AppState) -> String {
            task(state).session.playable().current_content()
        }

        const PLAIN: KeyModifiers = KeyModifiers::NONE;

        #[test]
        fn a_composed_character_is_not_rewritten_to_a_chord() {
            assert_eq!(content(&typed(&[('r', PLAIN), ('Ç', PLAIN)])), "Çest");
        }

        #[test]
        fn the_shift_rules_still_apply() {
            for (c, expected) in [('/', "?est"), ('a', "Aest")] {
                let state = typed(&[('r', PLAIN), (c, KeyModifiers::SHIFT)]);
                assert_eq!(content(&state), expected);
            }
        }

        #[test]
        fn an_unmapped_chord_does_not_become_its_bare_character() {
            for modifiers in [KeyModifiers::ALT, KeyModifiers::CONTROL] {
                let replaced = typed(&[('r', PLAIN), ('é', modifiers), ('é', PLAIN)]);
                assert_eq!(content(&replaced), "éest");

                let prompt = typed(&[('s', PLAIN), ('é', modifiers), ('Ç', PLAIN)]);
                let buffer = task(&prompt).input_state().pending_regex_prompt();
                assert_eq!(buffer.map(|(_, pattern)| pattern), Some("Ç"));
            }
        }
    }

    /// #504 / FR-204: an invalid `/` pattern reaches the simulator, which
    /// rejects it; the failure must be a recoverable `UserError` that leaves
    /// the player on the task screen with the session intact (#466).
    mod search_prompt_error_tests {
        use super::*;
        use crate::testing::update_executing_effects as update;

        fn task_state() -> AppState {
            let mut state = create_test_app_state();
            state.screen = TypedScreen::Task(TaskData::new(make_active_task_session()));
            state
        }

        fn type_keys(state: &mut AppState, keys: &str) -> Result<(), crate::error::UserError> {
            for c in keys.chars() {
                let key = KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE);
                if let Some(msg) = handle_task_keys(key, state) {
                    update(state, msg)?;
                }
            }
            if let Some(msg) =
                handle_task_keys(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE), state)
            {
                update(state, msg)?;
            }
            Ok(())
        }

        #[test]
        fn invalid_search_pattern_is_a_recoverable_error_and_keeps_the_task_screen() {
            let mut state = task_state();

            let result = type_keys(&mut state, "/a(");

            assert!(result.is_err(), "simulator must reject the pattern");
            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("player was thrown off the task screen: {:?}", state.screen);
            };
            assert_eq!(task_data.session.playable().action_count(), 0);
            assert!(task_data.input_state().state().is_base());
        }

        #[test]
        fn valid_search_pattern_executes_as_one_action() {
            let mut state = task_state();

            type_keys(&mut state, "/es").unwrap();

            let TypedScreen::Task(task_data) = &state.screen else {
                panic!("expected Task screen");
            };
            assert_eq!(task_data.session.playable().action_count(), 1);
        }
    }
}
