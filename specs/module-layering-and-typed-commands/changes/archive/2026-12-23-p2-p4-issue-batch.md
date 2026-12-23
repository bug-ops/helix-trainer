---
aliases:
  - Key State Machine in helix, Macros as Keys (delta)
tags:
  - sdd
  - delta
  - module-layering
created: 2026-12-23
status: implemented
related:
  - "[[module-layering-and-typed-commands/spec]]"
  - "[[constitution]]"
---

# Delta: Key State Machine in helix, Macros as Keys

> [!info] Change
> Merged into [[module-layering-and-typed-commands/spec]] on 2026-12-23 (P2-P4 issue batch (#795)).

## ADDED

None.

## MODIFIED

### FR-005 (#558, #795)

**Old**: "`input` keeps only the typestate machine, keymap overlay and key resolution."

**New**: the key state machine lives in `helix::keys` (`src/helix/keys/**`, moved from `src/input/typestate/**` and `src/input/keymap/context.rs` as a pure move), together with key tokenizing and the key-text functions that FR-002 places in `input/typestate/key_mapping.rs`. `input` keeps the keymap overlay and key resolution. No `input` re-export is left behind: importers are rewritten. The layering test passes with an empty allow-list. Breaking change in `CHANGELOG.md`.

### FR-014 (#795)

**Old**: "THE macro recorder, the dot-repeat recorder and the count path SHALL keep typed values (`RecordedAction`, `InsertEntryCommand`, a typed count) and SHALL NOT render a command to a string and parse it again."

**New**: THE macro recorder SHALL record keys and store them in a register as text, and replay SHALL read that text back through the key state machine (user decision: this reverses the rule for macros). THE dot-repeat recorder and the count path SHALL keep typed values (`InsertEntryCommand`, a typed count) and SHALL NOT render a command to a string and parse it again.

## REMOVED

None.

## Deviations

- `NormalCommand::parse` rejects a bare `f`, `F`, `t`, `T`, `r`, `/`, `?`, `K` or `Alt-K` and reads `^` as `gs`.
