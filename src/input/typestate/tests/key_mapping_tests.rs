//! Tests for `key_mapping` module

use std::borrow::Cow;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::grammar::commands::*;
use crate::input::typestate::key_mapping::{
    handle_insert_mode_input, is_count_compatible_command, key_to_command_string,
    map_key_to_helix_command, map_single_key_command, normalize_key_event, parse_helix_key_string,
};

// ============================================================================
// map_single_key_command tests
// ============================================================================

#[test]
fn test_map_single_key_movement_commands() {
    assert_eq!(
        map_single_key_command('h', KeyModifiers::NONE),
        Some(CMD_MOVE_LEFT)
    );
    assert_eq!(
        map_single_key_command('j', KeyModifiers::NONE),
        Some(CMD_MOVE_DOWN)
    );
    assert_eq!(
        map_single_key_command('k', KeyModifiers::NONE),
        Some(CMD_MOVE_UP)
    );
    assert_eq!(
        map_single_key_command('l', KeyModifiers::NONE),
        Some(CMD_MOVE_RIGHT)
    );
}

#[test]
fn test_map_single_key_word_movement() {
    assert_eq!(
        map_single_key_command('w', KeyModifiers::NONE),
        Some(CMD_MOVE_WORD_FORWARD)
    );
    assert_eq!(
        map_single_key_command('b', KeyModifiers::NONE),
        Some(CMD_MOVE_WORD_BACKWARD)
    );
    assert_eq!(
        map_single_key_command('e', KeyModifiers::NONE),
        Some(CMD_MOVE_WORD_END)
    );
}

#[test]
fn test_map_single_key_long_word_movement() {
    assert_eq!(
        map_single_key_command('W', KeyModifiers::SHIFT),
        Some(CMD_MOVE_LONG_WORD_FORWARD)
    );
    assert_eq!(
        map_single_key_command('B', KeyModifiers::SHIFT),
        Some(CMD_MOVE_LONG_WORD_BACKWARD)
    );
    assert_eq!(
        map_single_key_command('E', KeyModifiers::SHIFT),
        Some(CMD_MOVE_LONG_WORD_END)
    );
}

#[test]
fn test_map_single_key_selection_commands() {
    assert_eq!(
        map_single_key_command('x', KeyModifiers::NONE),
        Some(CMD_SELECT_LINE)
    );
    assert_eq!(
        map_single_key_command('X', KeyModifiers::SHIFT),
        Some(CMD_EXTEND_LINE)
    );
    assert_eq!(
        map_single_key_command('%', KeyModifiers::SHIFT),
        Some(CMD_SELECT_ALL)
    );
    assert_eq!(
        map_single_key_command(';', KeyModifiers::NONE),
        Some(CMD_COLLAPSE_SELECTION)
    );
    assert_eq!(
        map_single_key_command('v', KeyModifiers::NONE),
        Some(CMD_SELECT_MODE)
    );
}

#[test]
fn test_map_single_key_editing_commands() {
    assert_eq!(
        map_single_key_command('d', KeyModifiers::NONE),
        Some(CMD_DELETE_SELECTION)
    );
    assert_eq!(
        map_single_key_command('c', KeyModifiers::NONE),
        Some(CMD_CHANGE)
    );
    assert_eq!(
        map_single_key_command('i', KeyModifiers::NONE),
        Some(CMD_INSERT)
    );
    assert_eq!(
        map_single_key_command('a', KeyModifiers::NONE),
        Some(CMD_APPEND)
    );
    assert_eq!(
        map_single_key_command('I', KeyModifiers::SHIFT),
        Some(CMD_INSERT_LINE_START)
    );
    assert_eq!(
        map_single_key_command('A', KeyModifiers::SHIFT),
        Some(CMD_APPEND_LINE_END)
    );
    assert_eq!(
        map_single_key_command('o', KeyModifiers::NONE),
        Some(CMD_OPEN_BELOW)
    );
    assert_eq!(
        map_single_key_command('O', KeyModifiers::SHIFT),
        Some(CMD_OPEN_ABOVE)
    );
    assert_eq!(
        map_single_key_command('J', KeyModifiers::SHIFT),
        Some(CMD_JOIN_LINES)
    );
}

#[test]
fn test_map_single_key_indentation() {
    assert_eq!(
        map_single_key_command('>', KeyModifiers::SHIFT),
        Some(CMD_INDENT)
    );
    assert_eq!(
        map_single_key_command('<', KeyModifiers::SHIFT),
        Some(CMD_DEDENT)
    );
}

#[test]
fn test_map_single_key_case() {
    assert_eq!(
        map_single_key_command('~', KeyModifiers::SHIFT),
        Some(CMD_SWITCH_CASE)
    );
    assert_eq!(
        map_single_key_command('`', KeyModifiers::NONE),
        Some(CMD_SWITCH_CASE_ALT)
    );
}

// Regression tests for issue #377: a plain backtick keystroke was being
// rewritten to Alt-backtick by `normalize_key_event` before it ever reached
// `map_single_key_command`, so these exercise the full `map_key_to_helix_command`
// pipeline rather than calling `map_single_key_command` directly.
#[test]
fn test_map_key_plain_backtick_resolves_to_switch_case_alt() {
    let key = KeyEvent::new(KeyCode::Char('`'), KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_SWITCH_CASE_ALT));
}

#[test]
fn test_map_key_alt_backtick_resolves_to_switch_to_uppercase() {
    let key = KeyEvent::new(KeyCode::Char('`'), KeyModifiers::ALT);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_SWITCH_TO_UPPERCASE));
}

#[test]
fn test_normalize_key_event_does_not_touch_plain_backtick() {
    let key = KeyEvent::new(KeyCode::Char('`'), KeyModifiers::NONE);
    assert_eq!(normalize_key_event(key), key);
}

// Regression tests for issue #382: on the standard macOS US keyboard layout,
// Option+Shift+G composes U+02DD (˝) and Option+Shift+, composes U+00AF (¯).
// The table previously mismapped these to Alt-J and Alt-_ respectively.
#[test]
fn test_normalize_key_event_double_acute_accent_maps_to_alt_shift_g() {
    let key = KeyEvent::new(KeyCode::Char('˝'), KeyModifiers::NONE);
    let normalized = normalize_key_event(key);
    assert_eq!(normalized.code, KeyCode::Char('G'));
    assert!(normalized.modifiers.contains(KeyModifiers::ALT));
}

#[test]
fn test_normalize_key_event_macron_maps_to_alt_less_than() {
    // Mapped to the *shifted* char '<' (Shift+,), not bare ',', so it
    // doesn't alias the existing Alt-, entry for '≤' (see below).
    let key = KeyEvent::new(KeyCode::Char('¯'), KeyModifiers::NONE);
    let normalized = normalize_key_event(key);
    assert_eq!(normalized.code, KeyCode::Char('<'));
    assert!(normalized.modifiers.contains(KeyModifiers::ALT));
}

#[test]
fn test_normalize_key_event_almost_equal_and_macron_do_not_collide() {
    // Regression test for issue #382: '≤' (Option+,) and '¯' (Option+Shift+,)
    // must normalize to *distinct* KeyEvents. Mapping '¯' to bare ',' + ALT
    // (as originally proposed) would have made it indistinguishable from
    // '≤', the same class of aliasing bug the backtick fix (#377) guards
    // against for PhysicalKey lookups.
    let almost_equal = normalize_key_event(KeyEvent::new(KeyCode::Char('≤'), KeyModifiers::NONE));
    let macron = normalize_key_event(KeyEvent::new(KeyCode::Char('¯'), KeyModifiers::NONE));
    assert_ne!(almost_equal, macron);
    assert_eq!(almost_equal.code, KeyCode::Char(','));
    assert_eq!(macron.code, KeyCode::Char('<'));
}

// Regression tests for issue #381: ç and ß are plain, directly-typeable keys
// on AZERTY/ABNT (ç) and QWERTZ (ß) layouts, so they must pass through
// unmodified rather than being rewritten to Alt-c/Alt-s (same class of bug
// as the backtick fix in #377).
#[test]
fn test_normalize_key_event_does_not_touch_plain_c_cedilla() {
    let key = KeyEvent::new(KeyCode::Char('ç'), KeyModifiers::NONE);
    assert_eq!(normalize_key_event(key), key);
}

#[test]
fn test_normalize_key_event_does_not_touch_plain_sharp_s() {
    let key = KeyEvent::new(KeyCode::Char('ß'), KeyModifiers::NONE);
    assert_eq!(normalize_key_event(key), key);
}

#[test]
fn test_map_single_key_clipboard() {
    assert_eq!(
        map_single_key_command('y', KeyModifiers::NONE),
        Some(CMD_YANK)
    );
    assert_eq!(
        map_single_key_command('p', KeyModifiers::NONE),
        Some(CMD_PASTE_AFTER)
    );
    assert_eq!(
        map_single_key_command('P', KeyModifiers::SHIFT),
        Some(CMD_PASTE_BEFORE)
    );
    assert_eq!(
        map_single_key_command('R', KeyModifiers::SHIFT),
        Some(CMD_REPLACE_WITH_YANKED)
    );
}

#[test]
fn test_map_single_key_page_movement() {
    assert_eq!(
        map_single_key_command('b', KeyModifiers::CONTROL),
        Some(CMD_PAGE_UP)
    );
    assert_eq!(
        map_single_key_command('f', KeyModifiers::CONTROL),
        Some(CMD_PAGE_DOWN)
    );
    assert_eq!(
        map_single_key_command('u', KeyModifiers::CONTROL),
        Some(CMD_HALF_PAGE_UP)
    );
    assert_eq!(
        map_single_key_command('d', KeyModifiers::CONTROL),
        Some(CMD_HALF_PAGE_DOWN)
    );
}

/// #592: every Ctrl key of the Base-state handler is also a mapped key, so the
/// gameplay key dispatch cannot drop one the state machine knows.
#[test]
fn test_ctrl_command_table_backs_both_mappings() {
    use crate::input::typestate::ctrl_command;
    for c in ['b', 'f', 'u', 'd', 'c', 'r'] {
        let command = ctrl_command(c).expect("bound Ctrl key");
        assert_eq!(
            map_single_key_command(c, KeyModifiers::CONTROL),
            Some(command)
        );
        assert_eq!(
            map_key_to_helix_command(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)),
            Some(command)
        );
    }
    assert_eq!(
        map_single_key_command('r', KeyModifiers::CONTROL),
        Some(CMD_CTRL_R)
    );
}

#[test]
fn test_map_single_key_control_does_not_fall_back_to_bare_key_commands() {
    // Regression test for issue #198: Ctrl-modified keys must not resolve to
    // their unmodified counterparts (e.g. Ctrl-d must not become 'd' / delete).
    assert_eq!(
        map_single_key_command('d', KeyModifiers::CONTROL),
        Some(CMD_HALF_PAGE_DOWN)
    );
    assert_ne!(
        map_single_key_command('d', KeyModifiers::CONTROL),
        map_single_key_command('d', KeyModifiers::NONE)
    );
    assert_eq!(map_single_key_command('a', KeyModifiers::CONTROL), None);
}

#[test]
fn test_map_single_key_undo_redo() {
    assert_eq!(
        map_single_key_command('u', KeyModifiers::NONE),
        Some(CMD_UNDO)
    );
    assert_eq!(
        map_single_key_command('U', KeyModifiers::SHIFT),
        Some(CMD_REDO)
    );
}

#[test]
fn test_map_single_key_repeat() {
    assert_eq!(
        map_single_key_command('.', KeyModifiers::NONE),
        Some(CMD_REPEAT)
    );
}

#[test]
fn test_map_single_key_search() {
    // '/' opens the search prompt via a dedicated `base.rs` arm (#504).
    assert_eq!(map_single_key_command('/', KeyModifiers::NONE), None);
    assert_eq!(
        map_single_key_command('?', KeyModifiers::SHIFT),
        Some(CMD_SEARCH_BACKWARD)
    );
    assert_eq!(
        map_single_key_command('n', KeyModifiers::NONE),
        Some(CMD_SEARCH_NEXT)
    );
    assert_eq!(
        map_single_key_command('N', KeyModifiers::SHIFT),
        Some(CMD_SEARCH_PREV)
    );
    assert_eq!(
        map_single_key_command('*', KeyModifiers::SHIFT),
        Some(CMD_SEARCH_WORD)
    );
}

#[test]
fn test_map_single_key_selection_manipulation() {
    // 's'/'S' are handled by a dedicated `base.rs` arm (regex-selection
    // prompt transition), not `map_single_key_command`.
    assert_eq!(map_single_key_command('s', KeyModifiers::NONE), None);
    assert_eq!(map_single_key_command('S', KeyModifiers::SHIFT), None);
    assert_eq!(
        map_single_key_command('&', KeyModifiers::SHIFT),
        Some(CMD_ALIGN_SELECTIONS)
    );
    assert_eq!(
        map_single_key_command('_', KeyModifiers::SHIFT),
        Some(CMD_TRIM_SELECTIONS)
    );
    assert_eq!(
        map_single_key_command('C', KeyModifiers::SHIFT),
        Some(CMD_COPY_SELECTION_NEXT)
    );
    assert_eq!(
        map_single_key_command('K', KeyModifiers::SHIFT),
        Some(CMD_KEEP_MATCHING)
    );
}

/// #575: bare `,` keeps only the primary selection
#[test]
fn test_map_single_key_comma_is_keep_primary_selection() {
    assert_eq!(
        map_single_key_command(',', KeyModifiers::NONE),
        Some(CMD_KEEP_PRIMARY_SELECTION)
    );
    assert_eq!(
        map_single_key_command(',', KeyModifiers::ALT),
        Some(CMD_REMOVE_PRIMARY_SELECTION)
    );
}

#[test]
fn test_comma_after_select_regex_keeps_only_the_primary_range() {
    use crate::helix::AnyModeSimulator;
    use crate::input::typestate::{HandlerResult, InputStateMachine};

    let mut sim = AnyModeSimulator::new("fn add(a: i32, b: i32) -> i32 {\n".to_string());
    let mut sm = InputStateMachine::new();
    sim.execute_command("%").unwrap();
    sim.execute_command("s a").unwrap();
    for c in [',', 'd'] {
        let HandlerResult::Execute(cmd) =
            sm.process_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
        else {
            panic!("`{c}` must execute");
        };
        sim.execute_command(&cmd.to_string()).unwrap();
    }
    assert_eq!(
        sim.to_snapshot().content(),
        "fn dd(a: i32, b: i32) -> i32 {\n"
    );
}

/// #570: `Ctrl-c` reaches the machine as `toggle_comments`
#[test]
fn test_map_single_key_ctrl_c_is_toggle_comments() {
    assert_eq!(
        map_single_key_command('c', KeyModifiers::CONTROL),
        Some(CMD_TOGGLE_COMMENTS)
    );
}

#[test]
fn test_map_single_key_unknown() {
    assert_eq!(map_single_key_command('q', KeyModifiers::NONE), None);
    assert_eq!(map_single_key_command('Z', KeyModifiers::SHIFT), None);
    assert_eq!(map_single_key_command('1', KeyModifiers::NONE), None);
}

// ============================================================================
// is_count_compatible_command tests
// ============================================================================

#[test]
fn test_count_compatible_movement() {
    assert!(is_count_compatible_command('h', KeyModifiers::NONE));
    assert!(is_count_compatible_command('j', KeyModifiers::NONE));
    assert!(is_count_compatible_command('k', KeyModifiers::NONE));
    assert!(is_count_compatible_command('l', KeyModifiers::NONE));
    assert!(is_count_compatible_command('w', KeyModifiers::NONE));
    assert!(is_count_compatible_command('b', KeyModifiers::NONE));
    assert!(is_count_compatible_command('e', KeyModifiers::NONE));
}

#[test]
fn test_count_compatible_long_word() {
    assert!(is_count_compatible_command('W', KeyModifiers::SHIFT));
    assert!(is_count_compatible_command('B', KeyModifiers::SHIFT));
    assert!(is_count_compatible_command('E', KeyModifiers::SHIFT));
}

#[test]
fn test_count_compatible_selection() {
    assert!(is_count_compatible_command('x', KeyModifiers::NONE));
    assert!(is_count_compatible_command('X', KeyModifiers::SHIFT));
}

#[test]
fn test_count_compatible_editing() {
    assert!(is_count_compatible_command('d', KeyModifiers::NONE));
    assert!(is_count_compatible_command('c', KeyModifiers::NONE));
    assert!(is_count_compatible_command('J', KeyModifiers::SHIFT));
    assert!(is_count_compatible_command('>', KeyModifiers::SHIFT));
    assert!(is_count_compatible_command('<', KeyModifiers::SHIFT));
}

#[test]
fn test_count_compatible_undo_redo() {
    assert!(is_count_compatible_command('u', KeyModifiers::NONE));
    assert!(is_count_compatible_command('U', KeyModifiers::SHIFT));
}

#[test]
fn test_count_compatible_search_nav() {
    assert!(is_count_compatible_command('n', KeyModifiers::NONE));
    assert!(is_count_compatible_command('N', KeyModifiers::SHIFT));
}

#[test]
fn test_count_compatible_open_line() {
    assert!(is_count_compatible_command('o', KeyModifiers::NONE));
    assert!(is_count_compatible_command('O', KeyModifiers::SHIFT));
}

#[test]
fn test_count_not_compatible() {
    assert!(!is_count_compatible_command('p', KeyModifiers::NONE));
    assert!(!is_count_compatible_command('r', KeyModifiers::NONE));
}

/// #577
#[test]
fn test_count_compatible_yank_select_and_insert_entries() {
    for c in ['y', 'v', 'i', 'a'] {
        assert!(is_count_compatible_command(c, KeyModifiers::NONE), "{c}");
    }
    for c in ['I', 'A', 'C'] {
        assert!(is_count_compatible_command(c, KeyModifiers::SHIFT), "{c}");
    }
}

// ============================================================================
// map_key_to_helix_command tests
// ============================================================================

#[test]
fn test_map_key_char() {
    let key = KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_MOVE_LEFT));

    let key = KeyEvent::new(KeyCode::Char('W'), KeyModifiers::SHIFT);
    assert_eq!(
        map_key_to_helix_command(key),
        Some(CMD_MOVE_LONG_WORD_FORWARD)
    );
}

#[test]
fn test_map_key_special() {
    let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_ESCAPE));

    let key = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_BACKSPACE));

    let key = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_ARROW_LEFT));

    let key = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_ARROW_RIGHT));

    let key = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_ARROW_UP));

    let key = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), Some(CMD_ARROW_DOWN));
}

#[test]
fn test_map_key_unknown() {
    let key = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), None);

    let key = KeyEvent::new(KeyCode::Home, KeyModifiers::NONE);
    assert_eq!(map_key_to_helix_command(key), None);
}

// ============================================================================
// handle_insert_mode_input tests
// ============================================================================

#[test]
fn test_insert_mode_char() {
    let key = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
    let result = handle_insert_mode_input(key);
    assert!(result.is_some());
    assert_eq!(result.unwrap().as_ref(), "a");
}

#[test]
fn test_insert_mode_uppercase() {
    let key = KeyEvent::new(KeyCode::Char('Z'), KeyModifiers::SHIFT);
    let result = handle_insert_mode_input(key);
    assert!(result.is_some());
    assert_eq!(result.unwrap().as_ref(), "Z");
}

#[test]
fn test_insert_mode_special() {
    let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(handle_insert_mode_input(key).unwrap().as_ref(), CMD_ESCAPE);

    let key = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
    assert_eq!(
        handle_insert_mode_input(key).unwrap().as_ref(),
        CMD_BACKSPACE
    );

    let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(handle_insert_mode_input(key).unwrap().as_ref(), "\n");

    let key = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(handle_insert_mode_input(key).unwrap().as_ref(), "\t");
}

#[test]
fn test_insert_mode_arrows() {
    let key = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
    assert_eq!(
        handle_insert_mode_input(key).unwrap().as_ref(),
        CMD_ARROW_LEFT
    );

    let key = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
    assert_eq!(
        handle_insert_mode_input(key).unwrap().as_ref(),
        CMD_ARROW_RIGHT
    );

    let key = KeyEvent::new(KeyCode::Up, KeyModifiers::NONE);
    assert_eq!(
        handle_insert_mode_input(key).unwrap().as_ref(),
        CMD_ARROW_UP
    );

    let key = KeyEvent::new(KeyCode::Down, KeyModifiers::NONE);
    assert_eq!(
        handle_insert_mode_input(key).unwrap().as_ref(),
        CMD_ARROW_DOWN
    );
}

#[test]
fn test_insert_mode_unknown() {
    let key = KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE);
    assert!(handle_insert_mode_input(key).is_none());

    let key = KeyEvent::new(KeyCode::Home, KeyModifiers::NONE);
    assert!(handle_insert_mode_input(key).is_none());
}

#[test]
fn test_insert_mode_editing_chords() {
    let cases = [
        (KeyCode::Char('w'), KeyModifiers::CONTROL, "Ctrl-w"),
        (KeyCode::Char('u'), KeyModifiers::CONTROL, "Ctrl-u"),
        (KeyCode::Char('k'), KeyModifiers::CONTROL, "Ctrl-k"),
        (KeyCode::Char('d'), KeyModifiers::CONTROL, "Ctrl-d"),
        (KeyCode::Char('d'), KeyModifiers::ALT, "Alt-d"),
        (KeyCode::Backspace, KeyModifiers::ALT, "Alt-Backspace"),
        (KeyCode::Delete, KeyModifiers::NONE, "Delete"),
    ];
    for (code, mods, expected) in cases {
        let result = handle_insert_mode_input(KeyEvent::new(code, mods));
        assert_eq!(result.as_deref(), Some(expected), "{code:?} {mods:?}");
    }
}

/// #489: a Ctrl/Alt-modified char with no insert binding must not be typed.
#[test]
fn test_insert_mode_unbound_modified_chars_are_dropped() {
    for (c, mods) in [
        ('w', KeyModifiers::ALT),
        ('x', KeyModifiers::CONTROL),
        ('h', KeyModifiers::CONTROL),
    ] {
        let key = KeyEvent::new(KeyCode::Char(c), mods);
        assert_eq!(handle_insert_mode_input(key), None, "{c} {mods:?}");
    }
}

/// Windows reports `AltGr` characters as Ctrl+Alt+char; they must still type.
#[test]
fn test_insert_mode_altgr_chars_are_typed() {
    let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
    for c in ['@', '{', '[', 'w'] {
        let key = KeyEvent::new(KeyCode::Char(c), altgr);
        assert_eq!(
            handle_insert_mode_input(key).as_deref(),
            Some(c.to_string().as_str()),
            "{c}"
        );
    }
}

// ============================================================================
// parse_helix_key_string tests
// ============================================================================

#[test]
fn test_command_to_key_single_lowercase() {
    let key = parse_helix_key_string("h").unwrap();
    assert_eq!(key.code, KeyCode::Char('h'));
    assert_eq!(key.modifiers, KeyModifiers::NONE);
}

#[test]
fn test_command_to_key_single_uppercase() {
    let key = parse_helix_key_string("W").unwrap();
    assert_eq!(key.code, KeyCode::Char('W'));
    assert_eq!(key.modifiers, KeyModifiers::SHIFT);
}

#[test]
fn test_command_to_key_escape() {
    let key = parse_helix_key_string("Escape").unwrap();
    assert_eq!(key.code, KeyCode::Esc);
    assert_eq!(key.modifiers, KeyModifiers::NONE);
}

#[test]
fn test_command_to_key_arrows() {
    let key = parse_helix_key_string("Left").unwrap();
    assert_eq!(key.code, KeyCode::Left);

    let key = parse_helix_key_string("Right").unwrap();
    assert_eq!(key.code, KeyCode::Right);

    let key = parse_helix_key_string("Up").unwrap();
    assert_eq!(key.code, KeyCode::Up);

    let key = parse_helix_key_string("Down").unwrap();
    assert_eq!(key.code, KeyCode::Down);
}

#[test]
fn test_command_to_key_backspace() {
    let key = parse_helix_key_string("Backspace").unwrap();
    assert_eq!(key.code, KeyCode::Backspace);
}

#[test]
fn test_command_to_key_unknown_multichar() {
    assert_eq!(parse_helix_key_string("unknown"), None);
}

#[test]
fn test_command_to_key_empty() {
    assert_eq!(parse_helix_key_string(""), None);
}

// ============================================================================
// parse_helix_key_string tests
// ============================================================================

#[test]
fn test_parse_single_lowercase() {
    let key = parse_helix_key_string("c").unwrap();
    assert_eq!(key.code, KeyCode::Char('c'));
    assert_eq!(key.modifiers, KeyModifiers::NONE);
}

#[test]
fn test_parse_single_uppercase() {
    let key = parse_helix_key_string("C").unwrap();
    assert_eq!(key.code, KeyCode::Char('C'));
    assert!(key.modifiers.contains(KeyModifiers::SHIFT));
}

#[test]
fn test_parse_alt_lowercase() {
    let key = parse_helix_key_string("Alt-c").unwrap();
    assert_eq!(key.code, KeyCode::Char('c'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(!key.modifiers.contains(KeyModifiers::SHIFT));
}

#[test]
fn test_parse_alt_uppercase() {
    let key = parse_helix_key_string("Alt-C").unwrap();
    assert_eq!(key.code, KeyCode::Char('C'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(key.modifiers.contains(KeyModifiers::SHIFT));
}

#[test]
fn test_parse_alt_short_form() {
    let key = parse_helix_key_string("A-c").unwrap();
    assert_eq!(key.code, KeyCode::Char('c'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(!key.modifiers.contains(KeyModifiers::SHIFT));

    let key = parse_helix_key_string("A-C").unwrap();
    assert_eq!(key.code, KeyCode::Char('C'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(key.modifiers.contains(KeyModifiers::SHIFT));
}

#[test]
fn test_parse_ctrl_lowercase() {
    let key = parse_helix_key_string("Ctrl-c").unwrap();
    assert_eq!(key.code, KeyCode::Char('c'));
    assert!(key.modifiers.contains(KeyModifiers::CONTROL));
    assert!(!key.modifiers.contains(KeyModifiers::SHIFT));
}

#[test]
fn test_parse_ctrl_short_form() {
    let key = parse_helix_key_string("C-w").unwrap();
    assert_eq!(key.code, KeyCode::Char('w'));
    assert!(key.modifiers.contains(KeyModifiers::CONTROL));
}

#[test]
fn test_parse_shift_explicit() {
    let key = parse_helix_key_string("Shift-a").unwrap();
    assert_eq!(key.code, KeyCode::Char('a'));
    assert!(key.modifiers.contains(KeyModifiers::SHIFT));

    let key = parse_helix_key_string("S-a").unwrap();
    assert_eq!(key.code, KeyCode::Char('a'));
    assert!(key.modifiers.contains(KeyModifiers::SHIFT));
}

#[test]
fn test_parse_special_keys() {
    let key = parse_helix_key_string("Escape").unwrap();
    assert_eq!(key.code, KeyCode::Esc);

    let key = parse_helix_key_string("Backspace").unwrap();
    assert_eq!(key.code, KeyCode::Backspace);

    let key = parse_helix_key_string("Enter").unwrap();
    assert_eq!(key.code, KeyCode::Enter);

    let key = parse_helix_key_string("Tab").unwrap();
    assert_eq!(key.code, KeyCode::Tab);

    let key = parse_helix_key_string("Space").unwrap();
    assert_eq!(key.code, KeyCode::Char(' '));
}

#[test]
fn test_parse_arrow_keys() {
    let key = parse_helix_key_string("Left").unwrap();
    assert_eq!(key.code, KeyCode::Left);

    let key = parse_helix_key_string("Right").unwrap();
    assert_eq!(key.code, KeyCode::Right);

    let key = parse_helix_key_string("Up").unwrap();
    assert_eq!(key.code, KeyCode::Up);

    let key = parse_helix_key_string("Down").unwrap();
    assert_eq!(key.code, KeyCode::Down);
}

#[test]
fn test_parse_special_keys_short_form() {
    let key = parse_helix_key_string("esc").unwrap();
    assert_eq!(key.code, KeyCode::Esc);

    let key = parse_helix_key_string("bs").unwrap();
    assert_eq!(key.code, KeyCode::Backspace);

    let key = parse_helix_key_string("ret").unwrap();
    assert_eq!(key.code, KeyCode::Enter);
}

#[test]
fn test_parse_function_keys() {
    let key = parse_helix_key_string("F1").unwrap();
    assert_eq!(key.code, KeyCode::F(1));

    let key = parse_helix_key_string("F12").unwrap();
    assert_eq!(key.code, KeyCode::F(12));
}

#[test]
fn test_parse_navigation_keys() {
    let key = parse_helix_key_string("Home").unwrap();
    assert_eq!(key.code, KeyCode::Home);

    let key = parse_helix_key_string("End").unwrap();
    assert_eq!(key.code, KeyCode::End);

    let key = parse_helix_key_string("PageUp").unwrap();
    assert_eq!(key.code, KeyCode::PageUp);

    let key = parse_helix_key_string("PageDown").unwrap();
    assert_eq!(key.code, KeyCode::PageDown);

    let key = parse_helix_key_string("Insert").unwrap();
    assert_eq!(key.code, KeyCode::Insert);

    let key = parse_helix_key_string("Delete").unwrap();
    assert_eq!(key.code, KeyCode::Delete);
}

#[test]
fn test_parse_modifier_with_special_key() {
    let key = parse_helix_key_string("Ctrl-Space").unwrap();
    assert_eq!(key.code, KeyCode::Char(' '));
    assert!(key.modifiers.contains(KeyModifiers::CONTROL));

    let key = parse_helix_key_string("Alt-Enter").unwrap();
    assert_eq!(key.code, KeyCode::Enter);
    assert!(key.modifiers.contains(KeyModifiers::ALT));
}

#[test]
fn test_parse_special_characters() {
    let key = parse_helix_key_string("-").unwrap();
    assert_eq!(key.code, KeyCode::Char('-'));

    let key = parse_helix_key_string("Alt--").unwrap();
    assert_eq!(key.code, KeyCode::Char('-'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));

    let key = parse_helix_key_string("Alt-,").unwrap();
    assert_eq!(key.code, KeyCode::Char(','));
    assert!(key.modifiers.contains(KeyModifiers::ALT));

    let key = parse_helix_key_string("Alt-.").unwrap();
    assert_eq!(key.code, KeyCode::Char('.'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));

    let key = parse_helix_key_string("Alt-;").unwrap();
    assert_eq!(key.code, KeyCode::Char(';'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));

    let key = parse_helix_key_string("Alt-`").unwrap();
    assert_eq!(key.code, KeyCode::Char('`'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));

    let key = parse_helix_key_string("Alt-*").unwrap();
    assert_eq!(key.code, KeyCode::Char('*'));
    assert!(key.modifiers.contains(KeyModifiers::ALT));
}

#[test]
fn test_parse_empty_string() {
    assert!(parse_helix_key_string("").is_none());
}

#[test]
fn test_parse_invalid_string() {
    // Multi-character strings that are not recognized special keys
    assert!(parse_helix_key_string("unknown").is_none());
    assert!(parse_helix_key_string("xyz").is_none());
}

#[test]
fn test_parse_modifier_only() {
    // Modifier prefix without key should return None
    assert!(parse_helix_key_string("Alt-").is_none());
    assert!(parse_helix_key_string("Ctrl-").is_none());
    assert!(parse_helix_key_string("A-").is_none());
    assert!(parse_helix_key_string("C-").is_none());
}

#[test]
fn test_parse_case_insensitive_modifiers() {
    let key1 = parse_helix_key_string("Alt-c").unwrap();
    let key2 = parse_helix_key_string("alt-c").unwrap();
    assert_eq!(key1.code, key2.code);
    assert_eq!(key1.modifiers, key2.modifiers);

    let key1 = parse_helix_key_string("Ctrl-c").unwrap();
    let key2 = parse_helix_key_string("ctrl-c").unwrap();
    assert_eq!(key1.code, key2.code);
    assert_eq!(key1.modifiers, key2.modifiers);
}

#[test]
fn test_parse_case_insensitive_special_keys() {
    let key1 = parse_helix_key_string("Escape").unwrap();
    let key2 = parse_helix_key_string("escape").unwrap();
    assert_eq!(key1.code, key2.code);

    let key1 = parse_helix_key_string("ESCAPE").unwrap();
    assert_eq!(key1.code, KeyCode::Esc);
}

// ============================================================================
// Alt command mapping tests (map_single_key_command with ALT modifier)
// ============================================================================

#[test]
fn test_map_alt_c_lowercase_change_noyank() {
    // Alt-c: change_selection_noyank (lowercase)
    assert_eq!(
        map_single_key_command('c', KeyModifiers::ALT),
        Some(CMD_CHANGE_SELECTION_NOYANK)
    );
}

#[test]
fn test_map_alt_d_delete_selection_noyank() {
    // Alt-d: delete_selection_noyank (lowercase)
    assert_eq!(
        map_single_key_command('d', KeyModifiers::ALT),
        Some(CMD_DELETE_SELECTION_NOYANK)
    );
}

#[test]
fn test_map_alt_c_copy_selection_prev() {
    // Alt-C: copy_selection_on_prev_line (uppercase)
    assert_eq!(
        map_single_key_command('C', KeyModifiers::ALT | KeyModifiers::SHIFT),
        Some(CMD_COPY_SELECTION_PREV)
    );
}

#[test]
fn test_map_alt_j_join_selections_space() {
    // Alt-J: join_selections_space
    assert_eq!(
        map_single_key_command('J', KeyModifiers::ALT | KeyModifiers::SHIFT),
        Some(CMD_JOIN_SELECTIONS_SPACE)
    );
}

#[test]
fn test_map_alt_k_remove_matching() {
    // Alt-K: remove_selections
    assert_eq!(
        map_single_key_command('K', KeyModifiers::ALT | KeyModifiers::SHIFT),
        Some(CMD_REMOVE_MATCHING)
    );
}

#[test]
fn test_map_alt_s_split_on_newlines() {
    // Alt-s: split_selection_on_newline (lowercase)
    assert_eq!(
        map_single_key_command('s', KeyModifiers::ALT),
        Some(CMD_SPLIT_SELECTION_NEWLINES)
    );
}

#[test]
fn test_map_alt_x_shrink_to_line_bounds() {
    // Alt-x: shrink_to_line_bounds (lowercase)
    assert_eq!(
        map_single_key_command('x', KeyModifiers::ALT),
        Some(CMD_SHRINK_TO_LINE_BOUNDS)
    );
}

#[test]
fn test_map_alt_comma_remove_primary() {
    // Alt-,: remove_primary_selection
    assert_eq!(
        map_single_key_command(',', KeyModifiers::ALT),
        Some(CMD_REMOVE_PRIMARY_SELECTION)
    );
}

#[test]
fn test_map_alt_minus_merge_selections() {
    // Alt--: merge_selections
    assert_eq!(
        map_single_key_command('-', KeyModifiers::ALT),
        Some(CMD_MERGE_SELECTIONS)
    );
}

#[test]
fn test_map_alt_underscore_merge_consecutive() {
    // Alt-_: merge_consecutive_selections
    assert_eq!(
        map_single_key_command('_', KeyModifiers::ALT | KeyModifiers::SHIFT),
        Some(CMD_MERGE_CONSECUTIVE)
    );
}

#[test]
fn test_map_alt_dot_repeat_last_motion() {
    // Alt-.: repeat_last_motion
    assert_eq!(
        map_single_key_command('.', KeyModifiers::ALT),
        Some(CMD_REPEAT_LAST_MOTION)
    );
}

#[test]
fn test_map_alt_backtick_switch_uppercase() {
    // Alt-`: switch_to_uppercase
    assert_eq!(
        map_single_key_command('`', KeyModifiers::ALT),
        Some(CMD_SWITCH_TO_UPPERCASE)
    );
}

#[test]
fn test_map_alt_semicolon_flip_selections() {
    // Alt-;: flip_selections
    assert_eq!(
        map_single_key_command(';', KeyModifiers::ALT),
        Some(CMD_FLIP_SELECTIONS)
    );
}

#[test]
fn test_map_alt_asterisk_search_selection() {
    // Alt-*: search_selection
    assert_eq!(
        map_single_key_command('*', KeyModifiers::ALT | KeyModifiers::SHIFT),
        Some(CMD_SEARCH_SELECTION)
    );
}

#[test]
fn test_alt_does_not_affect_normal_commands() {
    // Without Alt, 'x' should be select_line, not shrink_to_line_bounds
    assert_eq!(
        map_single_key_command('x', KeyModifiers::NONE),
        Some(CMD_SELECT_LINE)
    );

    // Without Alt, 's' is unmapped here (handled by a dedicated `base.rs`
    // arm for the regex-selection prompt), not split_on_newlines.
    assert_eq!(map_single_key_command('s', KeyModifiers::NONE), None);

    // Without Alt, ';' should be collapse_selection, not flip_selections
    assert_eq!(
        map_single_key_command(';', KeyModifiers::NONE),
        Some(CMD_COLLAPSE_SELECTION)
    );

    // Without Alt, 'C' (Shift) should be copy_selection_next, not copy_selection_prev
    assert_eq!(
        map_single_key_command('C', KeyModifiers::SHIFT),
        Some(CMD_COPY_SELECTION_NEXT)
    );

    // Without Alt, 'J' (Shift) should be join_lines, not join_selections_space
    assert_eq!(
        map_single_key_command('J', KeyModifiers::SHIFT),
        Some(CMD_JOIN_LINES)
    );

    // Without Alt, 'K' (Shift) should be keep_matching, not remove_matching
    assert_eq!(
        map_single_key_command('K', KeyModifiers::SHIFT),
        Some(CMD_KEEP_MATCHING)
    );
}

#[test]
fn test_parse_all_alt_commands_from_plan() {
    // Alt-C: copy_selection_on_prev_line
    let key = parse_helix_key_string("Alt-C").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(key.modifiers.contains(KeyModifiers::SHIFT));
    assert_eq!(key.code, KeyCode::Char('C'));

    // Alt-J: join_selections_space
    let key = parse_helix_key_string("Alt-J").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(key.modifiers.contains(KeyModifiers::SHIFT));
    assert_eq!(key.code, KeyCode::Char('J'));

    // Alt-K: remove_selections
    let key = parse_helix_key_string("Alt-K").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(key.modifiers.contains(KeyModifiers::SHIFT));
    assert_eq!(key.code, KeyCode::Char('K'));

    // Alt-s: split_selection_on_newline (lowercase)
    let key = parse_helix_key_string("Alt-s").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(!key.modifiers.contains(KeyModifiers::SHIFT));
    assert_eq!(key.code, KeyCode::Char('s'));

    // Alt-x: shrink_to_line_bounds (lowercase)
    let key = parse_helix_key_string("Alt-x").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert!(!key.modifiers.contains(KeyModifiers::SHIFT));
    assert_eq!(key.code, KeyCode::Char('x'));

    // Alt-,: remove_primary_selection
    let key = parse_helix_key_string("Alt-,").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert_eq!(key.code, KeyCode::Char(','));

    // Alt--: merge_selections
    let key = parse_helix_key_string("Alt--").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert_eq!(key.code, KeyCode::Char('-'));

    // Alt-_: merge_consecutive_selections
    let key = parse_helix_key_string("Alt-_").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert_eq!(key.code, KeyCode::Char('_'));

    // Alt-.: repeat_last_motion
    let key = parse_helix_key_string("Alt-.").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert_eq!(key.code, KeyCode::Char('.'));

    // Alt-`: switch_to_uppercase
    let key = parse_helix_key_string("Alt-`").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert_eq!(key.code, KeyCode::Char('`'));

    // Alt-;: flip_selections
    let key = parse_helix_key_string("Alt-;").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert_eq!(key.code, KeyCode::Char(';'));

    // Alt-*: search_selection
    let key = parse_helix_key_string("Alt-*").unwrap();
    assert!(key.modifiers.contains(KeyModifiers::ALT));
    assert_eq!(key.code, KeyCode::Char('*'));
}

// ============================================================================
// key_to_command_string tests
// ============================================================================

#[test]
fn test_key_to_command_string_char_key() {
    let key = KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE);
    assert_eq!(
        key_to_command_string(key),
        Some(Cow::Owned("h".to_string()))
    );
}

#[test]
fn test_key_to_command_string_uppercase_char_key() {
    let key = KeyEvent::new(KeyCode::Char('G'), KeyModifiers::SHIFT);
    assert_eq!(
        key_to_command_string(key),
        Some(Cow::Owned("G".to_string()))
    );
}

#[test]
fn test_key_to_command_string_escape_key() {
    let key = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(key_to_command_string(key), Some(Cow::Borrowed("Escape")));
}

#[test]
fn test_key_to_command_string_backspace_key() {
    let key = KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE);
    assert_eq!(key_to_command_string(key), Some(Cow::Borrowed("Backspace")));
}

#[test]
fn test_key_to_command_string_arrow_keys() {
    assert_eq!(
        key_to_command_string(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE)),
        Some(Cow::Borrowed("Left"))
    );
    assert_eq!(
        key_to_command_string(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)),
        Some(Cow::Borrowed("Right"))
    );
    assert_eq!(
        key_to_command_string(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
        Some(Cow::Borrowed("Up"))
    );
    assert_eq!(
        key_to_command_string(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        Some(Cow::Borrowed("Down"))
    );
}

#[test]
fn test_key_to_command_string_enter_key() {
    let key = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert_eq!(key_to_command_string(key), Some(Cow::Borrowed("Enter")));
}

#[test]
fn test_key_to_command_string_tab_key() {
    let key = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
    assert_eq!(key_to_command_string(key), Some(Cow::Borrowed("Tab")));
}

#[test]
fn test_key_to_command_string_unknown_key_returns_none() {
    let key = KeyEvent::new(KeyCode::F(5), KeyModifiers::NONE);
    assert_eq!(key_to_command_string(key), None);
}

#[test]
fn test_key_to_command_string_home_key_returns_none() {
    let key = KeyEvent::new(KeyCode::Home, KeyModifiers::NONE);
    assert_eq!(key_to_command_string(key), None);
}

/// Regression test: an unmapped Alt-modified key must be dropped by
/// the fallback, not silently serialized as the bare character. Prior
/// to this fix, an unmapped Alt-z would reach the state machine as
/// plain "z", executing whatever "z" resolves to (view mode prefix)
/// instead of being ignored as an unrecognized command.
#[test]
fn test_key_to_command_string_unmapped_alt_key_is_dropped_not_serialized_as_bare_char() {
    let key = KeyEvent::new(KeyCode::Char('z'), KeyModifiers::ALT);
    assert_eq!(key_to_command_string(key), None);
}

#[test]
fn test_key_to_command_string_unmapped_ctrl_key_is_dropped_not_serialized_as_bare_char() {
    let key = KeyEvent::new(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(key_to_command_string(key), None);
}
