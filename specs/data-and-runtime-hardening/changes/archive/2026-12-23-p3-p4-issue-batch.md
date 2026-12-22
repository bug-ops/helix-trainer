---
aliases:
  - BOM, Stable Profile Bytes and Bracketed Paste (delta)
tags:
  - sdd
  - delta
  - persistence
  - ui
created: 2026-12-22
status: implemented
related:
  - "[[data-and-runtime-hardening/spec]]"
  - "[[constitution]]"
---

# Delta: BOM, Stable Profile Bytes and Bracketed Paste (delta)

> [!info] Change
> Merged into [[data-and-runtime-hardening/spec]] on 2026-12-23 (P3-P4 issue batch). The behavior reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection.

## ADDED

### FR-174 (#667)

WHEN `profile.json` or `config.json` starts with one UTF-8 byte order mark THE SYSTEM SHALL skip it and parse the rest. Saves write no byte order mark.

**Priority**: must

### FR-175 (#669)

Identical profile content SHALL serialize to identical bytes: persisted sets and maps (unlocked achievements, completed difficulties, quest commands used, performance data, scenario completions) are written in sorted order. Older profiles load unchanged. `last_activity` still changes on each launch by design.

**Priority**: must. Test: two insertion orders give equal bytes.

### FR-176 (#696)

THE SYSTEM SHALL enable bracketed paste at terminal setup and disable it on every restore path (exit, drop, panic hook). Both are best effort: a platform that does not support it (legacy Windows console) still starts and still restores the rest of the terminal.

**Priority**: must

### FR-177 (#696)

WHEN text is pasted THE SYSTEM SHALL ignore it on every screen and in every mode, Insert included, and show a short localized notice. No pasted character runs as a key, and the pasted text is never logged. **Platform limitation**: `crossterm` 0.29 reports a paste only from its Unix parser, so on Windows a paste still arrives as key presses and runs as commands; this requirement is not met there (#798).

**Priority**: must

## MODIFIED

None.

## REMOVED

None.

## Deviations

- `hx` inserts a paste verbatim; the trainer ignores it, because insertion would need a new recorded action for `.`, macros and the action counter.
- FR-177 is not met on Windows (#798).
