---
aliases:
  - Modern APIs, Miri Alerting, App Fuzz Target and Command Classification (delta)
tags:
  - sdd
  - delta
  - refactoring
  - ci
created: 2026-12-22
status: implemented
related:
  - "[[code-health-modern-apis-and-tech-debt/spec]]"
  - "[[constitution]]"
---

# Delta: Modern APIs, Miri Alerting, App Fuzz Target and Command Classification (delta)

> [!info] Change
> Merged into [[code-health-modern-apis-and-tech-debt/spec]] on 2026-12-23 (P3-P4 issue batch). The behavior reference is `hx` 25.07.1 with an empty configuration; tests assert text and selection.

## ADDED

### FR-011 (#661)

THE dead `checked_div` fallback of the average-time calculation SHALL be removed, `Option::map_or_default` used in the config load, and the remaining `assert!(matches!(..))` sites converted (FR-001). `String::from_utf8_lossy_owned` stays out (Rust 1.99).

**Priority**: should

### FR-012 (#738)

A failing Miri doctest step SHALL fail the workflow (no `continue-on-error`). WHEN a scheduled run has a job with result `failure` or `cancelled` (a timeout ends as `cancelled`) THE workflow SHALL comment on the open tracking issue, or create one with a priority label. Only that job has `issues: write`.

**Priority**: must

### FR-013 (#727)

THE fuzz crate SHALL have a target `app_keys` that drives `AppState` through its public API with a temporary profile: bounded key episodes on the task, arcade and review screens. It is part of the fuzz workflow matrix.

**Priority**: should

### FR-014 (#775)

The classification of commands that take character arguments (prefix and argument count) SHALL exist once, in `grammar::commands`, and be used by both quest matching and Select mode. No behavior change.

**Priority**: should

## MODIFIED

None.

## REMOVED

None.

## Deviations

- #727: the fuzz crate gains `crossterm` 0.29 (already locked) and enables the `test-util` feature.
- #738: the report job has not run on GitHub yet; the Miri shard time limit is a separate issue (#787).
