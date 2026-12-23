---
aliases:
  - Arcade Gamification Session Fixes
  - Gamification Live-Trigger Wiring and Notification Fixes
  - Double XP / Streak Freeze / Review Level-Up Fixes
tags:
  - sdd
  - spec
  - gamification
  - minigame
  - bug-fix
  - status/implemented
created: 2026-08-09
status: implemented
related:
  - "[[constitution]]"
  - "[[../end-game-summary-screen/spec]]"
  - "[[MOC-specs]]"
---

# Feature: Gamification Live-Trigger Wiring, Notifications, and Bookkeeping Fixes

> [!info] Metadata
> **Resolved by**: an iterative bug-fix thread across seven commits —
> `573fab8`, `1b1a8bb`, `04f0e8b`, `623e0a8`, `71ed504`, `a2b0185`,
> `e637c30` — each triggered by adversarial/impl-critic review of the
> previous PR, closing issues #256, #257, #267, #292, #309, #310, #317,
> #318, #319, #325, #345, #346, #376.
> **Status**: Implemented
> **Depth**: Lightweight spec, per this project's SDD scaling guidance.
> Each individual fix is small (a guard clause, a missing wiring call, a
> notification), but they form one continuous thread on the same
> subsystem (streaks/freezes/achievements/quests/level-ups/Daily
> Challenge), so they are grouped in one evolving document rather than
> one micro-package per commit. Originally scoped to `623e0a8` alone;
> broadened during the v0.6.0 spec sync (2026-08-10) to cover the full
> thread, which otherwise had no spec coverage anywhere in the
> repository.

> [!note] Not the Same Feature as `arcade-game-mode-variety`
> This is unrelated to GitHub issue #264 ("Arcade Game Mode Variety" — a
> proposed reflex-drill minigame mechanic, rejected NO-GO; see
> `specs/arcade-game-mode-variety/`). This spec covers a family of
> gamification bookkeeping/notification bugs in the *existing*
> Training/Arcade/review-session code paths, not a new game mode.

## 1. Overview

### Problem Statement

Streaks, streak freezes, achievements, quests, and Daily Challenge were
each fully implemented and unit-tested in isolation, but the wiring that
invokes them from live gameplay — and the player-facing notifications
confirming they fired — shipped incrementally and buggily across seven
commits, each surfaced by review of the one before it:

1. **`573fab8`** — `completed_quests_today`, streak-freeze eligibility, and
   achievement unlocks were never invoked from the live scenario-completion
   path: streaks could never increment, freezes could never be earned,
   achievements never unlocked for real players. Fixed by wiring
   `UserProfile::complete_quest` into quest completion, correcting freeze
   eligibility to "every quest generated today" (the quest generator caps
   at 4/day, so the previous fixed threshold of 5 was unreachable), and
   running `AchievementEngine::check_achievements` on scenario completion
   and profile load.
2. **`1b1a8bb`** — adversarial review of (1) found three more gaps: quest
   completion could double-award XP (a stale `previously_completed_quests`
   re-detection tracker ran alongside `award_quest_completion_xp`; removed,
   `QuestXpAward`'s return is now the single source of truth for both the
   applied XP and the results-screen breakdown); `StreakManager::update_streak`
   silently consumed a freeze with no player-facing notification (added
   `NotificationType::StreakFreezeUsed`); achievements unlocked correctly
   but had no persistent UI beyond a transient toast (added a scrollable
   `Achievements` screen, `TypedScreen::Achievements`, reachable via the
   `a` key, following the existing Statistics-screen pattern).
3. **`04f0e8b`** — arcade mode discarded the `leveled_up` result from all
   three of its `add_xp` calls (quest XP, scenario-completion XP,
   end-of-game XP), so level-ups during arcade play never notified, unlike
   training mode; all three now push `NotificationType::LevelUp`.
   `StreakChange::Broken` went through the same match site as `Protected`
   but was only logged at debug level; it now pushes a `StreakBroken`
   notification, gated on `was_streak > 0` to avoid notifying on a streak
   that was already at zero. `Protected`'s vestigial `used_freeze` field
   (always `true` in practice) was dropped.
4. **`623e0a8`** — three more bugs from review of (3): double XP on arcade
   replay (`handle_minigame_back_to_menu` re-ran game-over bookkeeping on a
   session already past `GameOver`); a zero-streak freeze guard gap
   symmetric to (3)'s `StreakBroken` fix but for `StreakFreezeUsed`
   (`StreakManager::update_streak` could consume a freeze and notify while
   `current_streak` was already 0); a missing `LevelUp` notification on the
   FSRS review-session completion path (`handle_next_review_command`
   discarded `add_xp`'s `leveled_up` result, unlike training/arcade).
5. **`71ed504`** — a single streak freeze protected a streak regardless of
   how long the absence was, treating a 2-day gap and a 60-day gap
   identically. A freeze now only covers a gap of up to
   `STREAK_FREEZE_MAX_GAP_DAYS` (3 days, a Friday-to-Monday weekend
   absence); beyond that the streak breaks normally and the freeze is left
   unconsumed. Lower-bounded at 2 days so a negative gap from a backwards
   clock or NTP correction can't silently consume the freeze.
6. **`a2b0185`** — `use_freeze` (the explicit/manual freeze-use path) had
   no gap-length check at all, diverging from (5)'s cap-aware policy on
   `update_streak`. Both now share a `try_consume_freeze` helper;
   `use_freeze` returns a distinct error instead of silently no-oping when
   the gap or streak state can't be covered. `StreakChange::Broken` and the
   `StreakBroken` notification gained a `freeze_could_not_cover_gap` flag
   so a break caused by an out-of-cap gap reads distinctly from a plain
   unprotected break.
7. **`e637c30`** — `ChallengeProgress::can_attempt`/`start_attempt`/
   `record_result` (Daily Challenge mode) were fully implemented and
   unit-tested but had no production call site: Daily Challenge could be
   launched unlimited times per day and best-score tracking never
   persisted. `handle_launch_minigame_mode` now checks `can_attempt` before
   creating a session and only consumes an attempt once the launch is
   actually going to succeed (after the empty-scenario-pool guard);
   `handle_minigame_game_over` records the result for Challenge-mode
   sessions across every exit path; the mode-selection submenu shows
   attempts remaining as `(N/3)`.

### Goal

Every gamification subsystem that ships implemented-and-tested code
(streaks, freezes, achievements, quests, level-ups, Daily Challenge)
actually fires during live gameplay, with a player-facing notification for
every state change, and no double-counting across the
Training/Arcade/review-session paths.

### Out of Scope

- Any change to XP formula, streak-freeze earning rules, or level
  thresholds — only the bookkeeping/guard/notification logic around
  existing rules
- Arcade game-mode variety (`arcade-game-mode-variety`, unrelated,
  separately researched and rejected)
- Daily Challenge's scenario-selection logic itself — only the
  attempt-cap/persistence wiring around it (item 7 above)
- The Achievements screen's layout/rendering beyond following the
  existing Statistics-screen pattern — not a distinct rendering spec

## 2. Acceptance Criteria (as shipped)

```
GIVEN an arcade minigame session has already reached the GameOver state
  (via handle_minigame_timeout, which ran game-over bookkeeping once)
WHEN  the player then triggers MiniGameBackToMenu (Esc/m/Ctrl-q)
THEN  handle_minigame_game_over does NOT run again for that session — no
      additional XP, games-played increment, or FSRS-failure record occurs
```
Test: `test_minigame_back_to_menu_after_game_over_does_not_double_award`
(`src/ui/state/handlers/minigame.rs`).

```
GIVEN a user profile whose current_streak is 0 (never started, or already
  broken) and a streak freeze is available
WHEN  a missed-day streak check runs
THEN  the freeze is NOT consumed and no StreakFreezeUsed notification is shown
```
Tests: `test_streak_freeze_not_consumed_when_streak_already_zero`
(`src/gamification/streak.rs`),
`test_handle_profile_ready_no_freeze_used_for_never_started_streak`
(`src/data_handling.rs`).

```
GIVEN a review session's completion XP award crosses a level threshold
WHEN  the review session completes
THEN  a NotificationType::LevelUp notification is shown reporting the new
      level, consistent with the training-mode and arcade-mode XP paths
```
Tests: `test_review_session_completion_notifies_on_level_up`,
`test_review_session_completion_no_level_up_notification_without_level_up`
(`src/ui/state/tests/review_tests.rs`).

```
GIVEN a quest is completed
WHEN  award_quest_completion_xp records XP
THEN  the previously-completed-quests re-detection tracker is not
      consulted — QuestXpAward is the single source of both the applied
      XP and the results-screen breakdown, so no quest can award XP twice
```

```
GIVEN a streak freeze is consumed to protect a streak
WHEN  StreakManager::update_streak protects it
THEN  a NotificationType::StreakFreezeUsed notification is shown, and
      unlocked achievements are reachable afterward via the scrollable
      TypedScreen::Achievements screen (key 'a')
```

```
GIVEN an arcade quest/scenario/end-of-game XP award crosses a level
  threshold
WHEN  that award applies
THEN  a NotificationType::LevelUp notification is shown, at parity with
      the training-mode path
```

```
GIVEN current_streak was nonzero and a missed day breaks it
WHEN  the break is recorded
THEN  a NotificationType::StreakBroken notification is shown, gated on
      was_streak > 0
```

```
GIVEN a streak-freeze-eligible gap exceeds STREAK_FREEZE_MAX_GAP_DAYS
  (3 days)
WHEN  update_streak evaluates the gap
THEN  the freeze is left unconsumed, the streak breaks, and the resulting
      StreakBroken notification's freeze_could_not_cover_gap flag is true
```

```
GIVEN a Daily Challenge session has already been attempted 3 times today
WHEN  the player tries to launch another Daily Challenge session
THEN  handle_launch_minigame_mode refuses the launch before creating a
      session, and the mode-selection submenu shows "(3/3)" attempts
      remaining, read live from the profile
```

## 3. Functional Requirements

| ID | Requirement | Priority |
|----|------------|----------|
| FR-001 | WHEN the player returns to the menu from the arcade game-over screen AND the minigame session has already reached the `GameOver` state THE SYSTEM SHALL NOT re-run game-over XP, games-played, or FSRS-failure bookkeeping for that session | must |
| FR-002 | WHEN a streak-freeze check occurs on a missed day AND the user's `current_streak` is already 0 THE SYSTEM SHALL NOT consume the available streak freeze and SHALL NOT emit a `StreakFreezeUsed` notification | must |
| FR-003 | WHEN a review session's completion XP award causes the profile to cross a level threshold THE SYSTEM SHALL emit a `LevelUp` notification reporting the new level, consistent with the training-mode and arcade-mode XP paths | must |
| FR-004 | WHEN quest-completion XP is awarded THE SYSTEM SHALL treat `QuestXpAward`'s return as the single source of truth for both the profile XP applied and the results-screen breakdown — no separate re-detection tracker may award it a second time | must |
| FR-005 | WHEN a streak freeze protects a streak THE SYSTEM SHALL emit a `NotificationType::StreakFreezeUsed` notification (previously silent), and WHEN an achievement unlocks THE SYSTEM SHALL make it reachable afterward via a scrollable `TypedScreen::Achievements` screen bound to the `a` key | must |
| FR-006 | WHEN an arcade quest, scenario-completion, or end-of-game XP award crosses a level threshold THE SYSTEM SHALL emit a `LevelUp` notification, and WHEN a nonzero streak breaks on a missed day THE SYSTEM SHALL emit a `StreakBroken` notification | must |
| FR-007 | WHEN a streak-freeze-eligible gap exceeds `STREAK_FREEZE_MAX_GAP_DAYS` (3 days, lower-bounded at 2) THE SYSTEM SHALL leave the freeze unconsumed and break the streak normally, in `update_streak`, the only freeze consumer (`use_freeze` was removed, #765); the resulting `StreakBroken` notification SHALL set `freeze_could_not_cover_gap` to distinguish it from a plain unprotected break | must |
| FR-008 | WHEN a Daily Challenge launch is attempted THE SYSTEM SHALL check `ChallengeProgress::can_attempt` before creating a session, consume an attempt only once the launch is actually going to succeed, record the result across every exit path, and display attempts remaining as `(N/3)` in the mode-selection submenu | must |

All eight requirements implemented as-is, confirmed by the regression
tests in each resolving commit.

## 4. Data Model

No new persistent entities beyond what the underlying subsystems already
declared. Changes are to bookkeeping guards, notification emission, and UI
surface:

| Entity | Description |
|--------|-------------|
| `TypedScreen::Achievements` / `AchievementsData` | New scrollable screen, key `a`, mirrors the Statistics-screen pattern |
| `NotificationType::{StreakFreezeUsed, StreakBroken, LevelUp}` | Player-facing notifications wired into every XP/streak path that previously fired silently or not at all |
| `StreakChange::Broken.freeze_could_not_cover_gap: bool` | Distinguishes an out-of-cap break from a plain unprotected one |
| `STREAK_FREEZE_MAX_GAP_DAYS` | Constant (3 days), cap enforced by `update_streak` |
| `ChallengeProgress` (`can_attempt`/`start_attempt`/`record_result`) | Pre-existing type, now actually invoked from `handle_launch_minigame_mode`/`handle_minigame_game_over` |

No changes to `Profile`, `CardState`, or `MiniGameStats` schema.

## 5. Edge Cases and Error Handling

| Scenario | Expected Behavior |
|----------|-------------------|
| Player quits mid-game (before `GameOver` state) via back-to-menu | `handle_minigame_game_over` still runs exactly once — the guard only suppresses the *second* run, not the first |
| User has never had an active streak but has a freeze from some other earned source | Freeze is preserved (not silently consumed), per FR-002 |
| Review session XP does not cross a level boundary | No `LevelUp` notification shown — existing no-op path |
| A missed-day gap is exactly `STREAK_FREEZE_MAX_GAP_DAYS` | Covered by the freeze (inclusive upper bound) |
| A missed-day gap is negative (backwards clock / NTP correction / time-zone change) | Amended 2026-11-13 (#660): the gap is a difference of local player days; a negative gap counts as the same day (streak continues), the freeze is not consumed, and the last activity day never moves backward; see [[local-day-boundary-for-daily-rules/spec]] FR-004 |
| Daily Challenge launch fails after the attempt was already consumed (e.g. empty scenario pool discovered late) | Attempt is only consumed once the launch is confirmed to succeed — a failed launch never burns an attempt |

## 6. Success Criteria

| ID | Metric | Target | Actual |
|----|--------|--------|--------|
| SC-001 | Regression tests pass for all fixes in this thread | All new tests across the 7 resolving commits pass | Met |
| SC-002 | No regression in `cargo nextest run --workspace --all-features --lib --bins` | 100% pass | Met |
| SC-003 | CHANGELOG.md documents every fix under its issue number | 12/12 issue references present under their respective `[Unreleased]`/release entries | Met |
| SC-004 | No remaining silent gamification state change (streak/freeze/level-up) without a player-facing notification | Verified by code review across all XP/streak call sites | Met |

## 7. Agent Boundaries

### Always (without asking)
- Run the full check suite after any change touching
  `src/gamification/streak.rs`, `src/gamification/quests.rs`,
  `src/gamification/achievements.rs`, `src/minigame/challenge.rs`,
  `src/ui/state/handlers/minigame.rs`, or
  `src/ui/state/handlers/review.rs`
- Preserve every guard condition documented in section 3 (FR-001..008)
  when refactoring these handlers
- Route a new gamification state change through a `NotificationType`
  rather than leaving it silent

### Never
- Remove the `is_game_over()` guard in `handle_minigame_back_to_menu`
  without an equivalent replacement — reintroduces double-XP (FR-001)
- Remove the `was_streak > 0` guard on `StreakFreezeUsed`/`StreakBroken`
  without an equivalent replacement — reintroduces zero-streak
  notifications (FR-002, FR-006)
- Add a second freeze consumer beside `update_streak` (FR-007, FR-053)
- Consume a Daily Challenge attempt before a launch is confirmed to
  succeed (FR-008)

## 8. Bug-Fix: Profile Level and XP Consistency (#450)

> [!info] Added 2026-11-10 (spec-first update for the P1-P3 bug batch)

`profile.json` is user-editable. A `level` inconsistent with `total_xp` (hand edit, downgrade, sync conflict) currently panics the Profile screen in debug builds (`attempt to subtract with overflow` in `UserProfile::xp_progress`, `attempt to add with overflow` for `level = u32::MAX`) and renders a garbage XP bar in release builds.

### 8.1 Requirements

| ID | Requirement | Priority |
|----|------------|----------|
| FR-009 | WHEN a profile is loaded THE SYSTEM SHALL recompute `level` from `total_xp` (single source of truth: the level-from-XP function), replacing a stored inconsistent value | must |
| FR-010 | WHEN `xp_progress` or the Profile screen computes progress for ANY `(level, total_xp)` pair THE SYSTEM SHALL use saturating arithmetic and SHALL NOT panic or wrap, including `level = u32::MAX` and `total_xp = 0` | must |
| FR-011 | WHEN level and `total_xp` are consistent THE SYSTEM SHALL render the same XP bar values as before this fix | must |
| FR-012 | WHEN the displayed XP-into-level value would be negative or exceed the level span THE SYSTEM SHALL clamp it to `[0, span]` so the bar never overflows its gauge | must |

### 8.2 Acceptance Criteria

```
GIVEN a profile with level 50 and total_xp 0
WHEN  the profile is loaded and the Profile screen is rendered
THEN  level is 1 (from XP) and the screen renders without panic
```
```
GIVEN a UserProfile constructed in memory with level u32::MAX and total_xp 0 (bypassing load)
WHEN  xp_progress and the render helper run
THEN  neither panics (debug and release overflow semantics) and the progress is within [0, span]
```
```
GIVEN level 1 with total_xp 1_000_000 in the file
WHEN  the profile is loaded
THEN  level equals level_from_xp(1_000_000) and the bar does not read "1000000/0 XP"
```

### 8.3 Edge Cases

| Scenario | Expected Behavior |
|----------|-------------------|
| `total_xp` at the maximum level boundary | Span is the last defined level span; progress clamped |
| Load recomputes a lower level than stored | No level notification is emitted for the silent correction [NEEDS CLARIFICATION: confirm no notification] |

### 8.4 Success Criteria

| ID | Metric | Target |
|----|--------|--------|
| SC-009 | Property test over arbitrary `(level, total_xp)` for `xp_progress` and the render computation | Never panics, result in range |
| SC-010 | Regression tests for the two reproduction profiles in #450 | Pass |

## 9. Bug-Fix Batch: Quest Registry, Quest Panic Paths, Session Ownership (#468, #469, #461)

> [!info] Added 2026-11-11 (spec-first update for the P2-P3 bug batch)
> FR numbers continue after FR-012. `QuestBonus.quest` stays a `String` in this batch (the typed `QuestId` arrives with #463, see the note below and section 10; #483 narrows other fields only; `MiniGameModeSelection.selected` is now the typed `MiniGameModeKind`, the index-based `mode_name`/`mode_description` were removed).

### 9.1 Requirements

| ID | Requirement | Issue | Priority |
|----|------------|-------|----------|
| FR-013 | THE QUEST TEMPLATE REGISTRY SHALL be loaded once, asynchronously, for the active locale (`rust_i18n::locale()`, not a hard-coded `"en"`), and owned by `ProgressState` as a typed slot with the states `Pending`, `Ready(Arc<QuestTemplateRegistry>)` and `Unavailable`; the event loop SHALL NOT parse quest templates on the UI thread, and the registry is not re-parsed on each refresh | #468 | must |
| FR-014 | THE DEAD async plumbing (`QuestRegistryReady`/`QuestRegistryError` handled but never sent, the unused async loader) SHALL be wired to the single loader or removed; the loader constructor is named for what it reads (embedded data, `from_embedded(locale)`) | #468 | must |
| FR-015 | `QuestGenerator::generate_quests` SHALL take only the inputs that affect its result (profile, registry, date); the unused `PerformanceTracker` and per-quest index parameters are dropped until a spec requires performance-aware quests | #468 | must |
| FR-016 | WHEN the registry slot is `Pending` at profile-ready time THE SYSTEM SHALL defer quest generation until it is `Ready`; WHEN it is `Unavailable` or has no template for a difficulty THE SYSTEM SHALL generate no quest for that slot and raise one warning notification, and SHALL NOT panic (`assert!` on an empty template list is removed) | #469 | must |
| FR-017 | THE MINIGAME and review sessions SHALL be owned by their screen data (`MiniGameData` owns the arcade session, `ReviewData` is the single owner of the review session read by the renderer), so a MiniGame screen cannot exist without a session; `GameState.minigame_session` and `GameState.review_session` are removed; a paused arcade run travels via `ReturnDestination::PausedMiniGame` | #461 | must |
| FR-018 | WHEN starting an arcade session finds no scenarios THE SYSTEM SHALL stay on the current screen and raise a notification instead of navigating to an inert MiniGame screen; this applies to `StartMiniGame`, arcade mode selection and `NavigateTo(MiniGame)` | #461 | must |

> [!success] Deferred items delivered (updated 2026-11-11)
> The parts originally deferred from this batch (#461 remainder and #482, #480, #481, #483) are specified in section 10 and delivered by the issues #527, #528, #529 and #530 (see the mapping there; #529 delivered the typed viewport and the single post-update `AppState::normalize_view`). The typed `QuestId` of #463 is delivered in [[data-and-runtime-hardening/spec#7.7 Command, scenario and quest identifiers (#463)|data-and-runtime-hardening section 7.7]]; `QuestBonus.quest` becomes that type.

### 9.2 Acceptance Criteria

```
GIVEN the embedded quest registry fails validation
WHEN  the profile loads with empty daily_quests
THEN  the app does not panic, no quests are generated for the affected slots, and one warning notification is shown
```
```
GIVEN the active locale is not "en" and a localized registry exists
WHEN  quests are generated
THEN  templates come from the active locale, parsed once at startup off the UI thread
```
```
GIVEN no scenarios are available
WHEN  the user selects an arcade mode
THEN  the user stays on the selection screen and sees a notification
```

### 9.3 Edge Cases

| Scenario | Expected Behavior |
|----------|-------------------|
| Profile arrives before the registry finishes loading | Quest refresh deferred until `Ready`; the profile is usable meanwhile |
| Locale without quest templates | Falls back to `en` (the i18n fallback), else `Unavailable` with the warning of FR-016 |
| Review screen state mutated by handlers | Mutates the session inside the screen value; render reads the same value (no second copy) |

### 9.4 Success Criteria

| ID | Metric | Target |
|----|--------|--------|
| SC-011 | Tests: empty/failed registry produces no panic and one warning; `Pending` defers generation | Pass |
| SC-012 | Handler tests: empty scenario set for each of the three arcade entry points keeps the screen | Pass |
| SC-013 | `GameState` no longer holds the minigame and review session `Option` fields (compile-time guarantee) | Pass |

## 10. Bug-Fix Batch: Completed-Task Ownership, Handler Outcomes, View Normalization, Feedback Outcome (#527, #528, #529, #530)

> [!info] Added 2026-11-11 (spec-first update; delivers the items deferred in section 9)
> FR numbers continue after FR-018. Issue mapping: #527 closes the remainder of #461 and #482; #528 closes #480; #529 closes #481; #530 closes #483.

### 10.1 Requirements

| ID | Requirement | Issue | Priority |
|----|------------|-------|----------|
| FR-019 | THE task screen data SHALL hold its session as a two-state value, `Active(session)` or `Completed(completed task)`, where the completed task owns the finished session, its feedback and its completion time; a completed task cannot exist without its session. The one-shot mailbox fields (`GameState.pending_completed_session`, `UIState.last_feedback`, `UIState.completion_time`) are removed, and the results screen reads the completed task from the screen data | #527 | must |
| FR-020 | WHEN a scenario completes THE SYSTEM SHALL transition the screen data from the active to the completed state in one `update()` step, with no intermediate state where completion data lives outside the screen | #527 | must |
| FR-021 | HANDLERS that cannot fail SHALL return a plain outcome value (state plus effects), not a `Result`; only handlers with a real failure path return `Result`. The dispatcher SHALL wrap both through one boundary that preserves the error policy of FR-050..FR-052, and the module-wide lint allowance for unnecessary `Result` wrapping is removed | #528 | must |
| FR-022 | THE VIEW state that depends on the terminal size or on list contents (menu selection and scroll offset, achievements scroll offset) SHALL be clamped in state, not only at render time: `UIState` stores the terminal size as a typed viewport, updated from the terminal resize event and read at loop start; ONE normalization function over the application state runs after every `update()` call and after every background data message, so every path (navigation, filter change, scenarios loaded, resize, and every rebuild of menu data from the remembered selection) is covered without per-handler clamps | #529 | must |
| FR-023 | THE LAYOUT arithmetic shared by state clamping and rendering (visible rows of the menu and the achievements list for a given viewport) SHALL be one pure function per list, used by both; the renderer keeps a read-only defensive clamp and takes the state by shared reference. The editor panel follows the same rule: the inner panel size that the view follows and the size that is rendered come from the same pure layout functions (#629) | #529 | must |
| FR-024 | THE RESULT of a finished task SHALL be one closed enum, `Optimal`, `Completed` or `Abandoned`, computed once; the boolean views `success` and `is_optimal` are derived from it. The tolerance rule that decides `Optimal` versus `Completed` is unchanged | #530 | must |

### 10.2 Acceptance Criteria

```
GIVEN a scenario is completed
WHEN  the results screen renders
THEN  the session, feedback and completion time come from the completed-task value in the screen data, and no mailbox field exists on UIState or GameState
```
```
GIVEN the terminal is resized smaller while the menu is open with a selection below the new last visible row
WHEN  the resize event is processed
THEN  the selection and scroll offset are within bounds in state before the next render
```
```
GIVEN the menu data is rebuilt from the remembered selection after a scenarios-loaded message with fewer scenarios
WHEN  the message has been handled
THEN  the selected index is within the new display count (the same post-update normalization covers it)
```
```
GIVEN a completion within tolerance but not at the optimal count
THEN  the feedback outcome is Completed, success is true and is_optimal is false (unchanged behavior)
```

### 10.3 Edge Cases

| Scenario | Expected Behavior |
|----------|-------------------|
| Resize event while a non-list screen is active | Normalization is a no-op for that screen |
| Zero-height viewport | Visible rows saturate to 0; selection stays valid, no panic |
| Data message arrives while the menu is open | Normalized after handling (FR-022) |
| Completed task | Stores its feedback next to the session: feedback derivation is fallible, so it is computed once at completion and not re-derived (FR-019) |
| Commands or `AbandonScenario` arrive during the command-success animation | Ignored (previously they acted on a placeholder session) |

### 10.4 Success Criteria

| ID | Metric | Target |
|----|--------|--------|
| SC-014 | Compile-time: no mailbox fields remain; the completed state requires its session | Pass |
| SC-015 | Render and normalization tests at several viewport heights, on resize, on filter shrink, and on each rebuild path of menu data from the remembered selection | Pass |
| SC-016 | Feedback tests assert outcome, `success` and `is_optimal` for optimal, within-tolerance and abandoned runs; existing results-screen tests stay green | Pass |
| SC-017 | The infallible handlers contain no `Ok(...)` wrapping and the lint allowance is gone | Pass |

## 11. Bug-Fix: Typed Quest Events and a Single Source of Quest Completion (#650, #652)

> [!info] Added 2026-11-13 (spec-first update for the typed-position batch)
> FR numbers continue after FR-024. Today `Message::UpdateQuestProgress` packs events into `command: Option<String>`, `scenario_completed: bool`, `scenario_id: Option<ScenarioId>` and `duration`; its only producer sends the dead combination (`scenario_completed: true, scenario_id: None`) while scenario completion reaches quests through a separate direct call. Quest completion is stored twice (`Quest.completed` and `completed_quests_today`), written at different times and correlated by list index.

### 11.1 Requirements

| ID | Requirement | Priority |
|----|------------|----------|
| FR-030 | QUEST progress SHALL be driven by one closed event type `QuestEvent` with the cases `CommandExecuted(NormalizedCommand)` and `ScenarioCompleted { id, duration }`. The quest message and the apply function take a `QuestEvent`; no `bool`/`Option` field combination can express an event that does nothing, and the typed command is never stringified and re-parsed on the way to the tracker | must |
| FR-031 | EACH scenario completion (training and arcade) SHALL reach quest progress exactly once, as `ScenarioCompleted` carrying the completion's duration; the zero-duration sentinel for "no time invested" is removed | must |
| FR-032 | ARCADE scenario completions SHALL count toward `TimeInvested` quests (their duration is the arcade scenario's duration). This is an intended behavior change, to be stated in the PR text and CHANGELOG | must |
| FR-033 | INSERT-mode typed text in arcade SHALL NOT count as command practice: only `CommandExecuted` events built from a typed Normal-mode command count toward `CommandPractice` quests (consistent with [[data-and-runtime-hardening/spec]] FR-158). This is an intended behavior change, to be stated in the PR text and CHANGELOG | must |
| FR-034 | WHETHER a quest is completed SHALL be stored once, as a per-quest two-state status (`InProgress`, `Completed { rewarded }`) where `rewarded` records that the completion XP was granted. The set `completed_quests_today` is derived from the quests and is not stored or written | must |
| FR-035 | STREAK increment and streak-freeze eligibility SHALL read the derived completed set (every quest in the `Completed` state, rewarded or not), the same state the quest UI and the XP award read | must |
| FR-036 | THE quest tracker SHALL return the ids of quests newly completed by an event (`#[must_use]`); the XP award runs on that return in the same function, before any early return, and nothing correlates quests by list position. The positional completion snapshot is removed. A quest already `Completed` is never returned again, so a completion cannot be awarded twice | must |
| FR-037 | LOADING a profile written by an earlier version SHALL succeed: the legacy `completed_quests_today` key is still read and parsed strictly (a malformed value is a load error of the document), used only to build `rewarded` below, and never written back (an older binary then reads a profile saved by this version as Corrupt: downgrade is unsupported, CHANGELOG breaking note); a legacy quest whose boolean `completed` is true loads as `Completed { rewarded }` with `rewarded` true exactly when its id was in the legacy set. No retroactive XP is granted on load. This extends the legacy-profile fixture of [[data-and-runtime-hardening/spec]] FR-155 | must |

### 11.2 Acceptance Criteria

```
GIVEN a daily TimeInvested quest and a scenario completed in arcade after 90 seconds
WHEN  the completion is handled
THEN  the quest progress grows by those 90 seconds, once
```
```
GIVEN an arcade scenario whose solution types text in Insert mode
WHEN  the scenario is played
THEN  no CommandPractice quest progress comes from the typed text
```
```
GIVEN two daily quests that both complete on the same scenario completion
WHEN  the event is applied
THEN  the tracker returns both ids, each is awarded exactly once, and the quest list order does not matter
```
```
GIVEN a legacy profile.json with completed_quests_today = [q1], a daily quest q1 with completed = true, and q2 with completed = true but absent from the set
WHEN  the profile loads
THEN  it loads without error; q1 is Completed{rewarded: true}, q2 is Completed{rewarded: false}; the saved file has no completed_quests_today key
```
```
GIVEN every quest of the day is Completed
WHEN  the streak is updated
THEN  the streak increments and the freeze-eligibility check sees the same count the quest UI shows
```

### 11.3 Edge Cases

| Scenario | Expected Behavior |
|----------|-------------------|
| Event arrives with no active quests | No change, empty return |
| Quest list refreshed between two events (new day) | The new quests start `InProgress`; no index correlation exists to go stale |
| `ScenarioCompleted` with zero duration | Counts as a completion with zero time; no sentinel meaning |
| A handler returns early after the event is applied | The award has already run (FR-036) |

### 11.4 Success Criteria

| ID | Metric | Target |
|----|--------|--------|
| SC-018 | Handler tests for FR-030..FR-036 including the double-completion case; `rg "scenario_completed: bool\|snapshot_quest_completion\|completed_quests_today" src/` | Pass; 0 matches outside the legacy-load shim |
| SC-019 | Legacy-profile fixture of the acceptance criterion above | Pass |

## 12. One Completion Record (#698, 2026-12-17)

### FR-038

THE SYSTEM SHALL derive one completion record from the scenario, the recorded actions and the duration, and SHALL apply it in both training and arcade mode through one service in this order: scenario history, XP, profile completion counters, speed and difficulty statistics, `commands_executed`, FSRS ([[fsrs-review-rating-and-session/spec]]), achievements (after all counters).

**Priority**: must

### FR-039

A completion SHALL be "perfect" WHEN its score equals the maximum points, so the scenario's action tolerance counts in both modes. Scenario history, achievements and profile counters read the same typed quality (`Perfect` or `Imperfect`).

**Priority**: must

### FR-040

Arcade completions SHALL, as training completions do, add to `commands_executed`, raise mastery level-up notifications and write scenario history (`attempts`, `attempts_today`, `perfect_count`). Arcade XP stays the arcade value, unscaled by history; training XP stays the history-scaled base. User decision 2026-12-17: the resulting effect on the next training XP of that scenario is intended.

**Priority**: must

### FR-041

THE SYSTEM SHALL NOT backfill profiles written by earlier versions with arcade completions that were never recorded.

**Priority**: must

### Acceptance criteria

```
GIVEN a scenario with tolerance above zero
WHEN it is solved in arcade within tolerance
THEN it counts as perfect, as the same keys do in training

GIVEN an arcade completion that raises a command's mastery level
THEN a mastery notification is shown and commands_executed grows by the action count
```

## 13. Specialist Achievement (#735, 2026-12-21)

### FR-042

The `Specialist` achievement SHALL unlock WHEN at least one command category is mastered, where:

- **tracked command**: a command that has a card in `PerformanceTracker` (`all_commands()`);
- **category**: the `helix::registry::metadata::Category` of the command registry entry whose key equals the card's `CommandId`. It is not `ScenarioCategory`. A card with no registry entry belongs to no category and neither counts nor blocks;
- **mastered category**: it holds at least TWO tracked commands and every one of them is at `MasteryLevel::Master`.

The two-command minimum keeps the condition distinct from `MasterOneCommand`. An already unlocked `Specialist` stays unlocked; `MasterOneCommand` and `MasterTenCommands` are unchanged. The achievement description in the locales states the new condition.

**Priority**: must

### Acceptance criteria

```
GIVEN one tracked command at Master
THEN  MasterOneCommand unlocks and Specialist does not

GIVEN two tracked commands of one category, both Master
THEN  Specialist unlocks

GIVEN a category with a Master command and a tracked command below Master, and no other mastered category
THEN  Specialist stays locked
```

## 14. Command Practice Quest Matching (#756, #771)

### FR-043

WHEN an executed Normal-mode command is compared with a `CommandPractice` quest THE SYSTEM SHALL compare the base command: every counted form advances it (`3w` counts for `w`, `2o` for `o`), every register form advances it (`"ay` counts for `y`, `"a2p` for `p`), and `ms`, `md`, `mr` and `r` advance their quest whatever their character arguments (`md(`, `mr([`, `rx`). One execution advances the quest by one, whatever the count. A counted `gg` advances the `gg` quest like every other counted form (#721); its FSRS card id is `gg` (not `G`) and `commands_used_today` records `2gg`. Existing `G` cards are not migrated. A typed `2G` is unchanged. Base-command matching applies to practice quests only; FSRS card ids, `commands_used_today` and `Exploration` quests keep their current command form.

**Priority**: must

### FR-044

Every `command` of a `command_practice` quest in `quests/en/daily.toml` SHALL be producible by some executed command, checked by a test. The quests naming `yy`, `0` and `$`, which are not Helix commands, SHALL name `y`, `gh` and `gl`, and the quest naming `G` (bare `G` is a no-op, as in `hx`) SHALL name `ge`, with matching user-visible texts. A stored quest with an old name is not migrated; it is replaced at the next daily reset.

**Priority**: must

## 15. Streak Freeze, Time Remainder, Pools and Metric Types (#636, #637, #675, #677, #765)

### FR-053 (#765)

`StreakManager::use_freeze`, `GamificationError` and `gamification::Result` SHALL be removed: they have no production caller and `use_freeze` spends a freeze without saving the streak. The automatic freeze in `update_streak` is unchanged.

**Priority**: must

### FR-054 (#677)

THE sub-minute remainder of time-invested quests SHALL persist in `profile.json` as whole seconds, with a serde default of 0 for older profiles, and be clamped below 60 on load.

**Priority**: must

### FR-055 (#637)

Quest progress notices SHALL take their text from the localized quest description used by the quest screen. The second English formatter is removed.

**Priority**: must

### FR-056 (#636)

THE Arcade and Survival lineups SHALL hand out shared scenarios from a pool (`ScenarioPool`) with no deep clone per selection. Order and selection rules are unchanged; an empty pool yields no scenario.

**Priority**: should

### FR-057 (#675)

Metric constructors (`PerformancePoint::new`, `PerformanceTier::from_metrics`, `ScoreCalculator::calculate`) SHALL take distinct types for time ratio and efficiency, so swapped arguments do not compile. The `PerformancePoint` fields `time_ratio` and `efficiency` are typed `Ratio` and `Efficiency`, and `new` stores them as given (#803). `Efficiency` is clamped to 0..=1 and maps NaN to 0. No scoring rule changes.

**Priority**: should

### FR-058 (#804)

THE scenario-completion quest description SHALL use a singular form for a target of one and a plural form otherwise.

**Priority**: should

> [!note] Deviations
> - Building the lineup pool still clones each scenario once per run.

## 16. See Also

- [[constitution]] — project principles
- [[local-day-boundary-for-daily-rules/spec]] — local-midnight day rule (#660)
- [[../end-game-summary-screen/spec|End-Game Summary Screen]] — sibling
  progress/gamification UI work from the same release cycle
- [[MOC-specs]] — all specifications
- CHANGELOG.md — entries for #256, #257, #267, #292, #309, #310, #317,
  #318, #319, #325, #345, #346, #376
- `specs/arcade-game-mode-variety/` — unrelated feature, do not confuse
  (see note above)
