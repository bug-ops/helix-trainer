---
aliases:
  - Paste After Unterminated Line, Search Register, Named Macros (delta)
tags:
  - sdd
  - delta
  - register
  - helix-simulator
created: 2026-12-22
status: proposed
related:
  - "[[register-command-mode-support/spec]]"
  - "[[constitution]]"
---

# Delta: Paste After Unterminated Line, Search Register, Named Macros (delta)

> [!info] Change
> Open delta against [[register-command-mode-support/spec]] for the P3-P4 issue batch. Until it is merged into the spec, this file is authoritative wherever the two differ. The behavior reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection.

## ADDED

### FR-236 (#674)

The `/` register SHALL be the only home of the search pattern and SHALL be readable and writable, as in `hx`:

- `/`, `?`, `*` and `Alt-*` write the raw pattern text to `/`;
- `n` and `N` read its first value and compile it;
- the text need not be a valid pattern: `"/y` on `(` succeeds and `"/p` pastes `(`;
- WHEN `n` or `N` reads an invalid or over-long pattern THE SYSTEM SHALL report `InvalidRegex` or `PatternTooLong` and leave selection and register unchanged; an empty register is a no-op;
- a prompt stores its text before compiling it, so after an invalid `/(` the next `n` reports that error and does not use the older pattern.

**Priority**: must. Cases: the above, plus `/foo Enter "/P` pastes `foo`, and `"/y` followed by `n` searches the yanked text.

### FR-237 (#674)

WHEN `s`, `S`, `K` or `Alt-K` is confirmed THE SYSTEM SHALL also write the pattern to `/`, so `n` continues with it (`hx` behavior).

**Priority**: must

### FR-238 (#674)

`*` and `+` SHALL remain in-memory stand-ins for the clipboard registers. THE SYSTEM SHALL NOT read or write the system clipboard. The user-facing key reference says so.

**Priority**: must

### FR-239 (#619)

A register SHALL hold either text values or a macro; the last write wins. `"<r>p` does not paste a macro, and `"<r>q` does not run yanked text. Recording and replay: [[regex-selection-and-macro-commands/changes/p3-p4-issue-batch]].

**Priority**: must

## MODIFIED

### FR-211 (#763)

**Old**: "WHEN a linewise paste targets the last line of a buffer with no trailing newline THE SYSTEM SHALL insert the line separator needed so the pasted line does not merge into the last line".

**New**: WHEN a linewise paste targets the last line of a buffer with no trailing line break THE SYSTEM SHALL insert the register text as is and add no separator, as `hx` does (`xyjp` on `ab\ncd` gives `ab\ncdab\n`; the #763 keys `j h c @ Escape p` on `}\n` give `}@\n`). Tests that pin the old separator are changed; a bundled scenario target that depended on it is corrected.

### FR-235 and section 13.3 (#674)

**Old**: "The `*`, `+` (clipboard) and `/` (last search) registers remain plain named storage; their hx special behavior is a known residual".

**New**: `/` follows FR-236 and FR-237; `*` and `+` follow FR-238. The residual row of section 13.3 is removed.

### FR-205

**Old**: "store the pattern so `n` and `N` continue from it (same state `*` uses)".

**New**: the pattern is stored in the `/` register (FR-236). The search state keeps only the direction and a compiled-pattern cache.

## REMOVED

None.

## Deviations

- `hx` keeps older searches in the `/` register; the trainer keeps only the last one.
