---
aliases:
  - Instance Lock, Document Cap, Signals and Crate-Wide Lints (delta)
tags:
  - sdd
  - delta
  - persistence
  - runtime
created: 2026-12-17
status: implemented
related:
  - "[[data-and-runtime-hardening/spec]]"
  - "[[constitution]]"
---

# Delta: Instance Lock, Document Cap, Signals and Crate-Wide Lints

> [!info] Change
> **Issues**: #706, #711, #695, #681, #692. Merged into [[data-and-runtime-hardening/spec]] on 2026-12-17.

## ADDED

### FR-170

THE single-instance warning SHALL use an OS advisory lock (`File::try_lock`) on `profile.json.lock`, held for the lifetime of the storage and its clones and released when the last clone drops or the process exits. No process id is written or read, no subprocess is spawned, and saving does not touch the lock. The file is opened with mode `0600` without truncation. A lock that would block reports "another instance is running" (the message names no pid); any other lock error is logged at `warn` and treated as acquired. Repeated acquisition through one storage or its clones succeeds. Deleting the profile keeps the lock file.

**Priority**: must

### FR-171

THE live document SHALL be capped at 1,000,000 characters. A command that would exceed the cap is refused with a typed `DocumentTooLarge` error shown to the player. The refusal is command-atomic (including a counted command and a macro replay): document, selection, mode, undo and redo history, registers, repeat buffer and macro recorder equal their state before the command, and no action is recorded. The guarantee is given by `AnyModeSimulator`, which the application uses; a typed `HelixSimulator` change near the cap may have applied its deletion before reporting the error.

**Priority**: must

### FR-172

WHERE the platform is Unix, WHEN the process receives SIGTERM or SIGHUP THE SYSTEM SHALL quit as for a normal quit: the profile is saved (subject to FR-001) and the terminal is restored.

**Priority**: must

### Acceptance criteria

```
GIVEN one running trainer
WHEN a second one starts on the same data directory
THEN the second warns, and after the first exits or crashes a new start does not warn

GIVEN a document near the cap
WHEN a counted paste would cross it
THEN an error is shown and the state equals the state before the command

GIVEN a running trainer
WHEN it receives SIGTERM
THEN the terminal leaves the alternate screen and the profile is saved
```

## MODIFIED

### FR-008

**Old:** ... temporary files (backup and save) SHALL be created with `O_EXCL` semantics (create-new); the profile lock file SHALL be read through the capped reader of FR-010.

**New:** ... temporary files (backup and save) SHALL be created with `O_EXCL` semantics (create-new). The lock file is never read (FR-170).

### FR-130

**Old:** THE modules `gamification`, `learning` and `config` SHALL enable `clippy::arithmetic_side_effects`, `clippy::indexing_slicing`, `clippy::unwrap_used` and `clippy::expect_used` as warnings for non-test code (module-level `cfg_attr`).

**New:** THE crate SHALL configure lints in the manifest: `unwrap_used` and `expect_used` warn crate-wide with test exemptions in `clippy.toml`, `allow_attributes` and `allow_attributes_without_reason` are denied, and `.cargo/config.toml` denies build warnings. cargo-mutants runs with `cap_lints = true`. `gamification`, `learning` and `config` keep `arithmetic_side_effects` and `indexing_slicing`. Every hit is fixed or carries a local `expect` with a reason; benches and examples are covered too.

### FR-131

**Old:** ... extreme chrono dates ...

**New:** ... date-library extremes ...

### FR-132

**Old:** ... a card's `due` date SHALL saturate to `DateTime::MAX_UTC` ...

**New:** ... a card's `due` instant SHALL saturate to the maximum instant of the date library ...

## REMOVED

None.


## Deviations

- #711 (architect-approved): `HelixSimulator` and `AnyModeSimulator` implement public `Clone`; FR-171's command-atomic refusal is implemented by a whole-state clone checkpoint.
- #681 (architect-approved): cargo-mutants is configured with `cap_lints = true`; FR-130 states it.
- The command-atomic guarantee of FR-171 holds through `AnyModeSimulator`, not for typed `HelixSimulator` changes.
- The cap bounds document size, not replay work: counted `q` and `.` can still be expensive (#672).
