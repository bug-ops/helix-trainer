---
aliases:
  - Prompt Errors, Replay Budget, Named Macros and mr Lookup (delta)
tags:
  - sdd
  - delta
  - helix-simulator
  - input-system
created: 2026-12-22
status: proposed
related:
  - "[[regex-selection-and-macro-commands/spec]]"
  - "[[constitution]]"
---

# Delta: Prompt Errors, Replay Budget, Named Macros and mr Lookup (delta)

> [!info] Change
> Open delta against [[regex-selection-and-macro-commands/spec]] for the P3-P4 issue batch. Until it is merged into the spec, this file is authoritative wherever the two differ. The behavior reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection.

## ADDED

### FR-131 (#668)

WHEN an invalid regular expression is confirmed in any regex or search prompt THE SYSTEM SHALL show a visible error message and leave text and selection unchanged; the failed command counts for nothing.

**Priority**: must

### FR-132 (#672)

One `q` key press SHALL execute at most 10,000 operations, its count and any replayed `.` included. WHEN the budget is exceeded THE SYSTEM SHALL report `ReplayBudgetExceeded` with a visible message and restore text and cursor to their state before the key. The budget is per key press, not per repetition.

**Priority**: must. Cases: a long macro with `999q`, a macro holding `.`, a macro just under the budget.

### FR-133 (#619)

`"<r>Q` SHALL record into register `<r>` and `"<r>q` SHALL replay it. A bare `Q`/`q` uses register `@`, the same slot as `"@Q`/`"@q`. A macro is stored as recorded commands, not key text.

**Priority**: must

### FR-134 (#619)

`"<r>q` SHALL accept a count typed after the register name (`"a3q`, FR-077 of the helix-core spec) and SHALL go through the same replay path as `q`, so FR-132 and `MAX_MACRO_DEPTH` apply to it. Tests include a counted named replay that exceeds the budget.

**Priority**: must

### FR-135 (#619)

WHEN register `<r>` holds no macro THE SYSTEM SHALL treat `"<r>q` as a no-op. A register holds text or a macro, last write wins ([[register-command-mode-support/changes/p3-p4-issue-batch]] FR-239).

**Priority**: must

### FR-136 (#620)

THE `.` recorder and the macro recorder SHALL stay separate: `.` holds one Insert session, a macro holds commands. The module documentation states this and the `TODO` marker is removed. No behavior change.

**Priority**: should

### FR-137 (#764)

WHEN `<from>` of `mr` is typed and no surrounding pair exists THE SYSTEM SHALL report the error at once and leave the pending state, so the next key is a new command. On `abc`: `mr(` then `d` reports the error and `d` runs (`bc`); `mr([` then `d` reports the error at `(`, then `[` starts a new key sequence that takes `d`, so the text stays `abc` (the #764 case). The check is read-only and fails exactly when `mr<from><to>` would fail. The abandoned `mr` is not a player action.

**Priority**: must

## MODIFIED

### FR-005 to FR-007 (#619)

**Old**: recording and replay use "a single unnamed macro slot".

**New**: they use the selected register, `@` by default (FR-133). All other rules are unchanged.

### Section 8, Ask First (#619)

**Old**: "Introducing named macro registers" needs approval.

**New**: approved by the user for this batch; it is no longer an Ask First item. Raising the replay budget of FR-132 is Ask First.

## REMOVED

Section 1 Out of Scope: the named macro registers bullet. Section 9: the open question on named macro registers. Section 10.4: "Named macro registers".

## Deviations

- `"<r>p` does not paste a macro and yanked text does not run as one.
- A macro cannot contain another `q`, because `q` is ignored while recording (`hx` blocks only the same register).
- #764 applies to live input only: a macro holds commands, not keys, so replay of an `mr` whose pair is missing still differs from `hx`.
