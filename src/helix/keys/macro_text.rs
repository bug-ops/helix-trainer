//! The key text of a macro, in the format `hx` 25.07.1 writes to a register
//!
//! A plain character is written bare and every other key as `<name>`, with `S-`, `A-` and `C-`
//! prefixes for the modifiers: `x<A-s>i<lt><minus><gt><space>x<esc>`. [`encode`] is what `Q`
//! stores and [`parse`] is what `q` reads, so any register that holds key text runs as a macro.

use std::borrow::Cow;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::key_mapping::apply_shift_rules;
use crate::helix::error::SimulatorError;

/// The keys `hx` spells by name.
const NAMED: [(&str, KeyCode); 18] = [
    ("backspace", KeyCode::Backspace),
    ("ret", KeyCode::Enter),
    ("left", KeyCode::Left),
    ("right", KeyCode::Right),
    ("up", KeyCode::Up),
    ("down", KeyCode::Down),
    ("home", KeyCode::Home),
    ("end", KeyCode::End),
    ("pageup", KeyCode::PageUp),
    ("pagedown", KeyCode::PageDown),
    ("tab", KeyCode::Tab),
    ("del", KeyCode::Delete),
    ("ins", KeyCode::Insert),
    ("esc", KeyCode::Esc),
    ("space", KeyCode::Char(' ')),
    ("minus", KeyCode::Char('-')),
    ("lt", KeyCode::Char('<')),
    ("gt", KeyCode::Char('>')),
];

/// The modifiers a key name carries, in the order `hx` writes them.
const MODIFIERS: [(&str, KeyModifiers); 3] = [
    ("S", KeyModifiers::SHIFT),
    ("A", KeyModifiers::ALT),
    ("C", KeyModifiers::CONTROL),
];

/// The highest function key `hx` names.
const MAX_FUNCTION_KEY: u8 = 24;

/// Write `keys` as key text.
///
/// A character carries its case, so Shift is not written for it. A key `hx` has no name for in
/// this vocabulary (media keys, lock keys, lone modifiers) is left out; no command and no
/// Insert-mode key is one of those.
///
/// # Examples
///
/// ```
/// use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
/// use helix_trainer::helix::keys::macro_text;
///
/// let keys = [
///     KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE),
///     KeyEvent::new(KeyCode::Char('<'), KeyModifiers::NONE),
///     KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
/// ];
/// assert_eq!(macro_text::encode(&keys), "i<lt><esc>");
/// ```
#[must_use]
pub fn encode(keys: &[KeyEvent]) -> String {
    let mut text = String::with_capacity(keys.len());
    for &key in keys {
        write_key(canonical(key), &mut text);
    }
    text
}

/// Read key text back into keys.
///
/// # Errors
///
/// [`SimulatorError::InvalidMacro`] on an unmatched `<` or `>`, an unknown key name or an
/// unknown or repeated modifier. Nothing of such a text is returned.
///
/// # Examples
///
/// ```
/// use helix_trainer::helix::keys::macro_text;
///
/// assert_eq!(macro_text::parse("x<A-s><ret>")?.len(), 3);
/// assert!(macro_text::parse("a>b").is_err());
/// # Ok::<(), helix_trainer::helix::error::SimulatorError>(())
/// ```
pub fn parse(text: &str) -> Result<Vec<KeyEvent>, SimulatorError> {
    let mut keys = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let tail = &rest[c.len_utf8()..];
        rest = match c {
            '<' => {
                let (body, after) = tail.split_once('>').ok_or(SimulatorError::InvalidMacro)?;
                keys.push(named_key(body).ok_or(SimulatorError::InvalidMacro)?);
                after
            }
            '>' => return Err(SimulatorError::InvalidMacro),
            _ => {
                keys.push(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
                tail
            }
        };
    }
    Ok(keys)
}

/// `key` with Shift folded into its character, the form `hx` compares keys in.
fn canonical(key: KeyEvent) -> KeyEvent {
    let key = apply_shift_rules(key);
    let mut modifiers = key.modifiers;
    if matches!(key.code, KeyCode::Char(_)) {
        modifiers.remove(KeyModifiers::SHIFT);
    }
    KeyEvent::new(key.code, modifiers)
}

fn write_key(key: KeyEvent, text: &mut String) {
    let name: Cow<'static, str> = match NAMED.iter().find(|(_, code)| *code == key.code) {
        Some(&(name, _)) => Cow::Borrowed(name),
        None => match key.code {
            KeyCode::Char(c) => Cow::Owned(c.to_string()),
            KeyCode::F(n) => Cow::Owned(format!("F{n}")),
            _ => return,
        },
    };
    let bare = key.modifiers.is_empty() && name.chars().count() == 1;
    if !bare {
        text.push('<');
    }
    for (prefix, modifier) in MODIFIERS {
        if key.modifiers.contains(modifier) {
            text.push_str(prefix);
            text.push('-');
        }
    }
    text.push_str(&name);
    if !bare {
        text.push('>');
    }
}

/// The key a `<...>` body names.
fn named_key(body: &str) -> Option<KeyEvent> {
    if body == "-" {
        return Some(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE));
    }
    let (prefixes, name) = match body.rsplit_once('-') {
        Some((prefixes, name)) => (Some(prefixes), name),
        None => (None, body),
    };
    let code = key_code(name)?;
    let mut modifiers = KeyModifiers::NONE;
    for prefix in prefixes.into_iter().flat_map(|p| p.split('-')) {
        let &(_, modifier) = MODIFIERS.iter().find(|(known, _)| *known == prefix)?;
        if modifiers.contains(modifier) {
            return None;
        }
        modifiers |= modifier;
    }
    Some(canonical(KeyEvent::new(code, modifiers)))
}

fn key_code(name: &str) -> Option<KeyCode> {
    if let Some(&(_, code)) = NAMED.iter().find(|(known, _)| *known == name) {
        return Some(code);
    }
    let mut chars = name.chars();
    match (chars.next()?, chars.as_str()) {
        (c, "") => Some(KeyCode::Char(c)),
        ('F', number) => number
            .parse()
            .ok()
            .filter(|n| (1..=MAX_FUNCTION_KEY).contains(n))
            .map(KeyCode::F),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    fn plain(c: char) -> KeyEvent {
        key(KeyCode::Char(c), KeyModifiers::NONE)
    }

    #[test]
    fn writes_the_hx_spelling() {
        let keys = [
            plain('x'),
            key(KeyCode::Char('s'), KeyModifiers::ALT),
            plain('i'),
            plain('<'),
            plain('-'),
            plain('>'),
            plain(' '),
            plain('x'),
            key(KeyCode::Esc, KeyModifiers::NONE),
        ];
        let text = "x<A-s>i<lt><minus><gt><space>x<esc>";

        assert_eq!(encode(&keys), text);
        assert_eq!(parse(text).unwrap(), keys);
    }

    #[test]
    fn shift_is_part_of_the_character() {
        for shifted in [
            key(KeyCode::Char('W'), KeyModifiers::SHIFT),
            key(KeyCode::Char('w'), KeyModifiers::SHIFT),
        ] {
            assert_eq!(encode(&[shifted]), "W");
        }
        let alt = key(KeyCode::Char('C'), KeyModifiers::ALT | KeyModifiers::SHIFT);
        assert_eq!(encode(&[alt]), "<A-C>");
        assert_eq!(parse("<S-w>").unwrap(), [plain('W')]);
    }

    #[test]
    fn writes_modifiers_and_named_keys() {
        let keys = [
            key(KeyCode::Char('r'), KeyModifiers::CONTROL),
            key(KeyCode::Char('-'), KeyModifiers::ALT),
            key(KeyCode::Backspace, KeyModifiers::ALT),
            key(KeyCode::Enter, KeyModifiers::NONE),
            key(KeyCode::Tab, KeyModifiers::NONE),
            key(KeyCode::F(5), KeyModifiers::NONE),
        ];
        let text = "<C-r><A-minus><A-backspace><ret><tab><F5>";

        assert_eq!(encode(&keys), text);
        assert_eq!(parse(text).unwrap(), keys);
    }

    #[test]
    fn reads_what_hx_reads() {
        assert_eq!(parse("-").unwrap(), [plain('-')]);
        assert_eq!(parse("<->").unwrap(), [plain('-')]);
        assert_eq!(parse("<x>\n").unwrap(), [plain('x'), plain('\n')]);
        assert_eq!(parse("").unwrap(), []);
    }

    #[test]
    fn rejects_unreadable_text() {
        for text in [
            "abc<C-", "abc>123", "wd<foo>", "<>", "<C-->", "<X-a>", "<A-A-a>", "<F25>", "<Esc>",
            "a<",
        ] {
            assert!(
                matches!(parse(text), Err(SimulatorError::InvalidMacro)),
                "{text:?}"
            );
        }
    }

    fn recordable_code() -> impl Strategy<Value = KeyCode> {
        prop_oneof![
            any::<char>().prop_map(KeyCode::Char),
            prop::sample::select(NAMED.map(|(_, code)| code).to_vec()),
            (1..=MAX_FUNCTION_KEY).prop_map(KeyCode::F),
        ]
    }

    fn recordable_key() -> impl Strategy<Value = KeyEvent> {
        (recordable_code(), any::<[bool; 3]>()).prop_map(|(code, held)| {
            let mut modifiers = KeyModifiers::NONE;
            for ((_, modifier), held) in MODIFIERS.into_iter().zip(held) {
                if held {
                    modifiers |= modifier;
                }
            }
            canonical(key(code, modifiers))
        })
    }

    proptest! {
        #[test]
        fn parse_reads_back_what_encode_writes(
            keys in prop::collection::vec(recordable_key(), 0..32)
        ) {
            prop_assert_eq!(parse(&encode(&keys)).unwrap(), keys);
        }

        #[test]
        fn parse_never_panics(text in "\\PC*") {
            let _: Result<_, _> = parse(&text);
        }
    }
}
