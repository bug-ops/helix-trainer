---
aliases:
  - Trainer Date Handling Moves From chrono to jiff (delta)
tags:
  - sdd
  - delta
  - dependencies
  - persistence
created: 2026-12-17
status: draft
related:
  - "[[code-health-modern-apis-and-tech-debt/spec]]"
  - "[[constitution]]"
---

# Delta: Trainer Date Handling Moves From chrono to jiff

> [!info] Change
> **Issues**: #692. Open delta of [[code-health-modern-apis-and-tech-debt/spec]]; applied to it and archived at spec sync.

## ADDED

### FR-008

THE trainer code SHALL NOT depend on `chrono`. `jiff` replaces it (current version checked when added): instants are `Timestamp`, `PlayerDay` wraps `civil::Date`, and `src/time.rs` is the only module that names the library.

**Priority**: must

### FR-009

THE `profile.json` wire format SHALL stay byte-compatible: a legacy-profile test loads a chrono-written file and round-trips it unchanged. Day differences keep truncating toward zero.

**Priority**: must

### FR-010

`chrono` remains in the lockfile through `helix-core`, so the advisory ignore in `deny.toml` stays and states that reason.

**Priority**: must

## MODIFIED

None.

## REMOVED

None.


## Deviations

None yet.
