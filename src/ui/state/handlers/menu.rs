//! Menu interaction message handlers
//!
//! Handles menu navigation and selection
//!
//! Type-safe handlers that receive `MenuData` directly instead of
//! performing runtime checks on `AppState`.

use crate::error::UserError;
use crate::helix::normal_command::NormalCommand;
use crate::input::typestate::{HandlerResult, InputState};
use crate::ui::layout::FIXED_MENU_ITEMS;
use crate::ui::state::{AppState, HandlerContext, HandlerOutcome, MenuData};
use crossterm::event::KeyEvent;
use std::num::NonZeroUsize;

/// Total number of menu items for a given filtered scenario count: scenarios plus the fixed trailing entries.
pub(crate) fn total_menu_items_for_count(scenario_count: usize) -> usize {
    scenario_count + FIXED_MENU_ITEMS
}

/// Total number of menu items: filtered scenarios plus the fixed trailing entries.
fn total_menu_items(ctx: &HandlerContext<'_>) -> usize {
    total_menu_items_for_count(ctx.game.scenario_collection.count())
}

/// Whether the machine is waiting in a state the menu grammar uses (count, `g`, count + `g`)
fn is_menu_pending(state: &InputState) -> bool {
    matches!(
        state,
        InputState::CountPending { .. }
            | InputState::GotoPending
            | InputState::CountedGotoPending { .. }
    )
}

/// Handle `MenuKey` message
///
/// Feeds the key to the menu's [`InputStateMachine`](crate::input::typestate::InputStateMachine)
/// and applies a completed navigation command. The menu grammar is count, `g` and count + `g`;
/// any other transition resets the machine and the key is dropped.
pub(crate) fn handle_menu_key(
    data: &mut MenuData,
    ctx: &HandlerContext<'_>,
    key: KeyEvent,
) -> HandlerOutcome {
    match data.input_state.process_key(key) {
        HandlerResult::Execute(command) => {
            data.input_state.reset();
            apply_menu_command(data, ctx, &command)
        }
        HandlerResult::Transition(_) => {
            if !is_menu_pending(data.input_state.state()) {
                data.input_state.reset();
            }
            HandlerOutcome::Stay
        }
        HandlerResult::Cancel | HandlerResult::Stay => {
            data.input_state.reset();
            HandlerOutcome::Stay
        }
    }
}

/// Map a resolved command (`j`, `5k`, `gg`, `12G`, ...) to menu navigation; anything else is ignored
fn apply_menu_command(
    data: &mut MenuData,
    ctx: &HandlerContext<'_>,
    command: &NormalCommand,
) -> HandlerOutcome {
    match command {
        NormalCommand::Registered { command, count } => {
            match (command.key(), count.map(NonZeroUsize::get)) {
                ("j", None) => handle_menu_down(data, ctx),
                ("k", None) => handle_menu_up(data),
                ("gg", None) => handle_menu_jump_to_first(data),
                ("gg", Some(n)) => handle_menu_jump_to(data, ctx, n),
                ("j", Some(n)) => handle_menu_down_by(data, ctx, n),
                ("k", Some(n)) => handle_menu_up_by(data, n),
                _ => HandlerOutcome::Stay,
            }
        }
        NormalCommand::GotoLine { count: None } => handle_menu_jump_to_last(data, ctx),
        NormalCommand::GotoLine { count: Some(n) } => handle_menu_jump_to(data, ctx, n.get()),
        _ => HandlerOutcome::Stay,
    }
}

/// Handle `MenuUp` message
///
/// Moves menu selection up (with bounds checking).
/// Type-safe handler that only accepts `MenuData`.
pub(crate) fn handle_menu_up(data: &mut MenuData) -> HandlerOutcome {
    data.input_state.reset();
    if data.selected_item > 0 {
        data.selected_item -= 1;
    }
    HandlerOutcome::Stay
}

/// Handle `MenuDown` message
///
/// Moves menu selection down (with bounds checking).
/// Type-safe handler that only accepts `MenuData` and `HandlerContext` for scenario count.
pub(crate) fn handle_menu_down(data: &mut MenuData, ctx: &HandlerContext<'_>) -> HandlerOutcome {
    data.input_state.reset();
    let max_items = total_menu_items(ctx);
    if data.selected_item < max_items - 1 {
        data.selected_item += 1;
    }
    HandlerOutcome::Stay
}

/// Handle `MenuUpBy` message
///
/// Moves menu selection up by N items (with bounds checking).
pub(crate) fn handle_menu_up_by(data: &mut MenuData, count: usize) -> HandlerOutcome {
    data.selected_item = data.selected_item.saturating_sub(count);
    HandlerOutcome::Stay
}

/// Handle `MenuDownBy` message
///
/// Moves menu selection down by N items (with bounds checking).
pub(crate) fn handle_menu_down_by(
    data: &mut MenuData,
    ctx: &HandlerContext<'_>,
    count: usize,
) -> HandlerOutcome {
    let max_items = total_menu_items(ctx);
    let max_index = max_items.saturating_sub(1);
    data.selected_item = (data.selected_item + count).min(max_index);
    HandlerOutcome::Stay
}

/// Handle `MenuJumpToFirst` message (gg)
///
/// Jumps to first menu item.
pub(crate) fn handle_menu_jump_to_first(data: &mut MenuData) -> HandlerOutcome {
    data.selected_item = 0;
    HandlerOutcome::Stay
}

/// Handle `MenuJumpToLast` message (G)
///
/// Jumps to last menu item.
pub(crate) fn handle_menu_jump_to_last(
    data: &mut MenuData,
    ctx: &HandlerContext<'_>,
) -> HandlerOutcome {
    let max_items = total_menu_items(ctx);
    data.selected_item = max_items.saturating_sub(1);
    HandlerOutcome::Stay
}

/// Handle `MenuJumpTo` message ({n}G or {n}gg)
///
/// Jumps to specific menu item (1-indexed like Helix line numbers).
pub(crate) fn handle_menu_jump_to(
    data: &mut MenuData,
    ctx: &HandlerContext<'_>,
    line: usize,
) -> HandlerOutcome {
    let max_items = total_menu_items(ctx);
    // Convert 1-indexed to 0-indexed, clamping to valid range
    let target = line.saturating_sub(1).min(max_items.saturating_sub(1));
    data.selected_item = target;
    HandlerOutcome::Stay
}

/// Handle `MenuSelect` message
///
/// Executes action based on currently selected menu item.
/// Uses `HandlerContext` to delegate to other handlers and perform transitions.
pub(crate) fn handle_menu_select(
    selected: usize,
    state: &mut AppState,
) -> Result<HandlerOutcome, UserError> {
    let scenario_count = state.game.scenario_collection.count();

    if selected < scenario_count {
        // Start selected scenario (0..scenario_count-1)
        let mut ctx = HandlerContext::new(
            &mut state.ui,
            &mut state.game,
            &mut state.progress,
            &state.config,
        );
        super::scenario::handle_start_scenario(&mut ctx, selected)
    } else if selected == scenario_count {
        // Review Commands (index = scenario_count)
        let mut ctx = HandlerContext::new(
            &mut state.ui,
            &mut state.game,
            &mut state.progress,
            &state.config,
        );
        Ok(super::review::handle_start_review_session(&mut ctx))
    } else if selected == scenario_count + 1 {
        // View Profile (index = scenario_count + 1)
        Ok(super::profile::handle_show_profile(&mut state.screen))
    } else if selected == scenario_count + 2 {
        // Statistics (index = scenario_count + 2)
        Ok(super::profile::handle_show_statistics(&mut state.screen))
    } else if selected == scenario_count + 3 {
        // Quit (index = scenario_count + 3). Routes through `handle_quit_app`
        // (not a direct `state.ui.running = false`) so a live paused arcade
        // session reachable from the menu still gets its game-over
        // bookkeeping awarded - see #324.
        Ok(super::handle_quit_app(state))
    } else {
        Ok(HandlerOutcome::Stay)
    }
}
