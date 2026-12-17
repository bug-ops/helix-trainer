---
aliases:
  - Trainer Date Handling Moves From chrono to jiff (delta)
tags:
  - sdd
  - delta
  - dependencies
  - persistence
created: 2026-12-17
status: implemented
related:
  - "[[code-health-modern-apis-and-tech-debt/spec]]"
  - "[[constitution]]"
---

# Delta: Trainer Date Handling Moves From chrono to jiff

> [!info] Change
> **Issues**: #692. Merged into [[code-health-modern-apis-and-tech-debt/spec]] on 2026-12-17.

## ADDED

### FR-008

THE trainer code SHALL NOT depend on `chrono`. `jiff` replaces it (current version checked when added): instants are `Timestamp`, `PlayerDay` wraps `civil::Date`, and `src/time.rs` is the only module that names the library.

**Priority**: must

### FR-009

THE `profile.json` wire format SHALL stay byte-compatible: a legacy-profile test loads a chrono-written file and round-trips it unchanged. Day differences keep truncating toward zero. Values outside the date library's range (years beyond 9999) load saturated and are not preserved byte for byte.

**Priority**: must

### FR-010

`chrono` remains in the lockfile through `helix-core`, so the advisory ignore in `deny.toml` stays and states that reason.

**Priority**: must

## MODIFIED

None.

## REMOVED

None.


## Deviations

- #692: serde is hand-written (the `serde` feature of `jiff` is not used) to keep the chrono text form.
- #692: years outside the `jiff` range saturate on load, and a leap second `:60` reads as `:59`.
- #692: `jiff` caches the system time zone, so a zone changed during a session can apply up to 5 minutes later.
