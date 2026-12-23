---
aliases:
  - Non-ASCII Keyboard Arguments and Prompt Text (delta)
tags:
  - sdd
  - delta
  - input-system
created: 2026-12-22
status: implemented
related:
  - "[[custom-helix-keymap-support/spec]]"
  - "[[constitution]]"
---

# Delta: Non-ASCII Keyboard Arguments and Prompt Text (delta)

> [!info] Change
> Merged into [[custom-helix-keymap-support/spec]] on 2026-12-23 (P3-P4 issue batch). The behavior reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection.

## ADDED

### FR-016 (#778)

WHEN the input layer waits for a character argument (`f`, `t`, `F`, `T`, `r`, `ms`, `md`, `mr`, `mi`, `ma`, `"`) or collects prompt text THE SYSTEM SHALL accept any non-control character, non-ASCII included. The character is literal:

- the macOS composed-character table does not apply (`Ç` and `¬` stay characters);
- the Shift rules of command keys still apply (Shift+`/` is `?`, Shift+`a` is `A`), from one shared implementation;
- keys with Ctrl or Alt, and named keys, are handled as before, so unbound chords stay ignored;
- prompt length limits count bytes and are never exceeded by a multi-byte character;
- the literal is not normalized a second time downstream.

**Priority**: must

## MODIFIED

### FR-002

**Old**: a physical key is translated to canonical keys once at the gameplay input boundary.

**New**: unchanged for command keys. A character taken as an argument or prompt text is not a command key: it bypasses the remap overlay, as before, and follows FR-016.

## REMOVED

None.

## Deviations

- An unbound non-ASCII key now cancels a pending prefix, like an unbound ASCII one.
- On Windows, AltGr characters arrive as Ctrl+Alt and are still dropped as arguments and prompt text (#796); not reproduced on Windows.
- An unbound Alt chord still leaves `f` pending (#797).
