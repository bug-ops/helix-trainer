---
aliases:
  - Registers Hold Text Only (delta)
tags:
  - sdd
  - delta
  - registers
  - macros
created: 2026-12-23
status: proposed
related:
  - "[[register-command-mode-support/spec]]"
  - "[[constitution]]"
---

# Delta: Registers Hold Text Only

> [!info] Change
> Open delta against [[register-command-mode-support/spec]] for the P2-P4 issue batch (#795). Merged into the spec and archived at spec sync.

## ADDED

None.

## MODIFIED

### FR-239 (#619, #795)

**Old**: "A register SHALL hold either text values or a macro; the last write wins. `"<r>p` does not paste a macro, and `"<r>q` does not run yanked text."

**New**: A register SHALL hold text values only; the last write wins. A recorded macro is one text value in key format, so `"<r>p` pastes it, and `"<r>q` runs any single text value as keys. Recording and replay: [[regex-selection-and-macro-commands/spec]].

### NFR-001 (#795)

**Old**: "the existing typestate pattern in `src/input/typestate/`".

**New**: the existing typestate pattern in `src/helix/keys/`.

## REMOVED

None.

## Deviations

_Filled at spec sync._
