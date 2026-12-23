---
aliases:
  - FSRS-7 Model Adoption
  - FSRS-7 Go/No-Go Evaluation
tags:
  - sdd
  - spec
  - research
  - learning-scheduler
  - fsrs
  - status/implemented
created: 2026-11-10
status: implemented
related:
  - "[[constitution]]"
  - "[[fsrs-7-crate-migration/spec]]"
  - "[[fsrs-proptest-coverage-gap/README]]"
  - "[[MOC-specs]]"
---

# Feature: Evaluate Switching the Scheduler from the FSRS-6 Model to the FSRS-7 Model

> [!info] Metadata
> **Source**: research CI cycle finding (priority P4, research)
> **Status**: Evaluated 2026-11-12, decision record in section 11: DEFER. The corpus is synthetic only and the elapsed form that `LL7` uses was not fixed before the numbers were seen, so no GO is valid. Sensitivity: fractional elapsed fails the multi-day tolerance (NO-GO form); whole-day elapsed would pass both bars. The model switch stays unimplemented. The review log ([[review-event-log/spec]], #638) and the `--log` mode of the example (#639) are implemented; the re-run is #640.
> **Depth**: Lightweight spec, per this project's SDD scaling guidance. This is a go/no-go evaluation, not an implementation commitment: it specifies what must be measured and how the decision is made, not how the model is wired in.
> **Prerequisite**: [[fsrs-7-crate-migration/spec|FSRS-7 crate migration]] (mechanical `fsrs` 6.x to 7.0.0 bump)

> [!abstract]
> `fsrs` 7.0.0 (released 2026-11-10) ships the FSRS-7 model: 34 parameters, fractional (sub-day) intervals, and a second "fast stability" trace (`MemoryState.stability_fast`). The trainer is on the FSRS-6 model (`fsrs = "6.6"`, 21 parameters, via `src/learning/performance.rs`). The upstream benchmark claims materially better same-day-review accuracy (RMSE about 0.381 to about 0.326, per earlier research notes, not independently verified here). Because a trainer session drills many commands several times in one sitting, same-day behavior is its dominant regime. This spec defines an offline, deterministic evaluation that decides whether adopting the FSRS-7 model is worth its migration cost.

## 1. Overview

### Problem Statement

The scheduler (`src/learning/performance.rs`, `src/learning/scheduler.rs`) models each command's memory with FSRS-6 and works at day granularity: it passes `elapsed_days: u32` to `FSRS::next_states`, stores `scheduled_days: u32` and a `due: DateTime<Utc>` derived from it, and clamps intervals to at least one day. A learner who repeats a command several times within one session therefore gets coarse, day-quantized updates for exactly the short-term behavior the trainer exercises most.

FSRS-7 is designed for this regime, but adopting it is not a drop-in change:

- Sub-day elapsed time and intervals must be represented somewhere (7.0.0 exposes `next_states_with_elapsed_days` for fractional elapsed time).
- `MemoryState` gains `stability_fast`; the persisted `~/.config/helix-trainer/profile.json` stores only `stability` and `difficulty`.
- The current retrievability code reads the decay exponent from `FSRS_PARAMS[20]` (`performance.rs`, `update_fsrs_state`). FSRS-7 retrievability does not depend on w[20] and the parameter table has 34 entries, so this read is invalid for FSRS-7 and must be replaced by the model's own `FSRS::current_retrievability`.
- No automatic FSRS-6 to FSRS-7 state conversion exists in the crate (only `memory_state_from_sm2` and full-history replay), so existing review history needs an explicit migration decision.
- `FSRS::new(&[])` now defaults to FSRS-7, so the model choice becomes implicit unless pinned.

Whether the accuracy gain justifies this cost for a single-user, offline trainer is unknown. The decision needs evidence, not a changelog claim.

### Goal

A documented go/no-go decision, backed by a reproducible offline simulation, on whether the scheduler should adopt the FSRS-7 model, with explicit decision criteria fixed before the numbers are seen.

### Out of Scope

- The mechanical crate bump itself (owned by [[fsrs-7-crate-migration/spec|fsrs-7-crate-migration]]).
- Implementing the model switch, the state migration, or sub-day scheduling. Those become a separate spec if and only if the decision is GO.
- Training or optimizing FSRS parameters on user data (see NFR-002).
- Changing the learning UX, review screens, or gamification rules.
- The residual proptest defects #433 and #434 (see [[fsrs-proptest-coverage-gap/README|FSRS proptest coverage gap]]).

## 2. User Stories

### US-001: Accurate short-term scheduling

AS A learner drilling the same Helix command several times in one session
I WANT the scheduler to model my forgetting within the session, not only across days
SO THAT repeated drills are spaced and surfaced when I actually need them again.

**Acceptance criteria:**
```
GIVEN a recorded review sequence containing several reviews of one command on the same day
WHEN the FSRS-6 and FSRS-7 models are each replayed over it
THEN the evaluation reports the prediction error of each model on those same-day reviews
```

### US-002: No lost progress

AS A returning learner with existing review history
I WANT my progress to survive any scheduler change
SO THAT I do not have to relearn commands I already know.

**Acceptance criteria:**
```
GIVEN an existing profile.json written by the FSRS-6 scheduler
WHEN the evaluation assesses migration options
THEN it reports, per option, how many cards change due date or state and by how much
```

### US-003: Informed maintainer decision

AS A maintainer
I WANT a go/no-go recommendation with pre-declared criteria
SO THAT the model switch is adopted only if it measurably helps the trainer's regime.

**Acceptance criteria:**
```
GIVEN the evaluation results
WHEN the decision criteria in FR-006 are applied
THEN the outcome is exactly one of GO, NO-GO, or DEFER, with the numbers that justify it
```

## 3. Functional Requirements

| ID | Requirement | Priority |
|----|------------|----------|
| FR-001 | WHEN the evaluation runs THE SYSTEM SHALL replay recorded review sequences through both the FSRS-6 and FSRS-7 models using the crate's own simulation/evaluation facilities, entirely offline | must |
| FR-002 | THE evaluation SHALL define its input corpus: (a) anonymized or synthetic review sequences modeled on trainer sessions (multiple same-session repeats per command), and (b) the maintainer's own profile history if available. A real recorded corpus is captured going forward by [[review-event-log/spec]]; existing history before capture is not reconstructable, because the profile stores current state, not a per-review log. | must |
| FR-003 | THE evaluation SHALL report ONE primary metric separately for same-day reviews (elapsed under 1 day) and multi-day reviews (elapsed of 1 day or more): the mean LOG-LOSS of the predicted retrievability against the recalled (1) or forgotten (0) outcome. Binned RMSE is reported as a secondary metric and does not enter the decision. The mapping of a trainer attempt to the 1-4 FSRS rating is defined by [[fsrs-review-rating-and-session/spec]] (FR-004..FR-006: failure is Again; success is Easy for ratio <= 1.5, Good for <= 3.0, otherwise Hard); the binary recall outcome is success versus failure. The evaluation takes it from there, not invented. | must |
| FR-004 | WHEN comparing models THE evaluation SHALL use identical inputs, ratings, and timestamps for both, with FSRS-7 run both with default parameters and, if applicable, with the elapsed time passed as fractional days | must |
| FR-005 | THE evaluation SHALL assess each candidate representation of sub-day elapsed time and interval (keep day-quantized, store fractional days, store seconds) for impact on `Scheduler` due-item selection and on daily quest generation and reset, which currently assume day granularity. [NEEDS CLARIFICATION: should "due" within a session be able to resurface a card minutes later, and does that conflict with the existing session/quest design?] | must |
| FR-006 | THE decision criteria are FIXED here, before any result is inspected (user decision D-437, 2026-11-11). With `LL6` and `LL7` the mean log-loss of FSRS-6 and FSRS-7 on the same events and `gain_same = (LL6_same - LL7_same) / LL6_same`: (a) GO when the corpus is valid (FR-011) AND `gain_same >= 5%` (FSRS-7 at least 5% better on same-day reviews) AND `LL7_multi <= 1.01 * LL6_multi` (FSRS-7 at most 1% worse on multi-day reviews); (b) NO-GO when the corpus is valid and either `gain_same < 5%` or `LL7_multi > 1.01 * LL6_multi`; (c) DEFER when the corpus is NOT valid (FR-011). The numbers are reported as measured; nothing is averaged across the same-day and multi-day groups. ELAPSED FORM (clarification of 2026-11-12, see section 11): the form of elapsed time that reaches `LL7` MUST be declared BEFORE a run, as the form the production scheduler will actually feed to the model, and the verdict is stated for THAT form only; any other form is recorded as a sensitivity result and is not averaged in. A form chosen after the numbers are seen is not a valid basis for GO. The current scheduler is day-granular (`elapsed_days: u32`, day-quantized due dates) and the sub-day due and quest design of FR-005 is unresolved, so the form to declare for the next run is whole-day elapsed days; FSRS-7 fed fractional elapsed days is the sub-day sensitivity | must |
| FR-007 | THE evaluation SHALL enumerate state-migration options for existing profiles (reset, derive `stability_fast` via serde default, replay of reconstructable history, approximate mapping) with the user-visible consequences of each | must |
| FR-008 | THE evaluation SHALL confirm that retrievability for FSRS-7 is obtained through `FSRS::current_retrievability` rather than from `FSRS_PARAMS[20]` | must |
| FR-009 | THE evaluation SHALL record the model/parameter-set choice that `FSRS::new` would make implicitly, and require it be pinned explicitly in any GO follow-up | should |
| FR-010 | THE evaluation SHALL produce a written decision record in this package stating the outcome, evidence, and, for GO, the follow-up spec scope | must |
| FR-011 | THE corpus-validity condition for DEFER is fixed in advance. A corpus is VALID only when ALL hold: (V1) it holds at least 5,000 scored same-day events and at least 5,000 scored multi-day events; (V2) the verdict of FR-006 computed separately on each of at least 5 generator seeds is the SAME on every seed (any disagreement is DEFER, not a majority vote); (V3) at most 10% of generated or recorded events are excluded (out-of-order timestamps, clock skew); (V4) the outcome generator is model-neutral, that is NEITHER FSRS-6 NOR FSRS-7 (for example power-law forgetting with seeded noise), and the decision record says so; a corpus generated by either FSRS model is invalid by construction. Real review logs of the maintainer may extend the corpus only under the Ask-First rule of section 8 | must |
| FR-012 | THE evaluation tool SHALL be ONE dev-only example, `examples/fsrs_model_eval.rs`, committed with the change: seeded and offline (NFR-001, NFR-002), replaying the same events through FSRS-6 and FSRS-7 (FR-004) and printing the FR-003 metrics and the FR-006/FR-011 verdict. It adds no dependency, edits no manifest and does not change shipped code (NFR-004, section 8). The user approved this file (D-437). A follow-up issue records whatever the evaluation excludes. The decision record (FR-010) is written after the run, in this package | must |

## 4. Non-Functional Requirements

| ID | Category | Requirement |
|----|----------|-------------|
| NFR-001 | Determinism | WHEN run twice on the same inputs and seed THE evaluation SHALL produce identical metrics; any randomness is seeded. |
| NFR-002 | Privacy / offline | The evaluation and any resulting scheduler SHALL run with no network access and SHALL NOT send review data off-device; no parameter optimization on user data may require a network. |
| NFR-003 | Startup cost | A GO outcome SHALL not measurably increase application startup time; construction of the model and loading of profile data stays within the existing startup path. [NEEDS CLARIFICATION: current baseline startup measurement.] |
| NFR-004 | Dependency hygiene | The evaluation SHALL NOT add dependencies to the shipped binary; the tooling is the dev-only example of FR-012, with no new dependency, and passes `cargo deny check`. |
| NFR-005 | Reproducibility | The evaluation procedure and inputs SHALL be documented so a maintainer can rerun it against a future crate release. |

## 5. Data Model

| Entity | Description | Key Attributes |
|--------|-------------|----------------|
| `CommandPerformance` (existing) | Per-command scheduling record | `stability`, `difficulty`, `scheduled_days: u32`, `due`, `last_review` |
| `MemoryState` (crate, FSRS-7) | Model memory state | `stability`, `difficulty`, `stability_fast` |
| Review sequence (evaluation input) | Ordered timestamped ratings for one command | timestamps, rating 1-4, recall outcome |
| Decision record | Output of FR-010 | outcome, metrics, criteria, migration option |

## 6. Edge Cases and Error Handling

| Scenario | Expected Behavior |
|----------|-------------------|
| Existing profile has `stability`/`difficulty` but no `stability_fast` | Evaluated as a migration option (FR-007); must never panic on load. |
| Corpus has too few same-day reviews to separate the models | Outcome is DEFER, not GO. |
| Sub-day due times interact with daily quest reset at midnight | Assessed under FR-005; any GO follow-up must resolve it explicitly. |
| Parameter table length differs between models (21 vs 34) | Any code indexing a parameter by position is flagged (FR-008). |
| FSRS-7 better same-day but worse multi-day | Applied per FR-006 tolerance; reported, not averaged away. |
| Clock skew or review timestamps out of order in history | Excluded from the corpus and counted in the report. |

## 7. Success Criteria

| ID | Metric | Target |
|----|--------|--------|
| SC-001 | Decision criteria fixed and recorded before results are inspected | yes |
| SC-002 | Both models evaluated on identical inputs, same-day and multi-day reported separately | yes |
| SC-003 | Evaluation reproducible (identical metrics on rerun) | 100% |
| SC-004 | Migration options enumerated with per-option user impact | all four options in FR-007 |
| SC-005 | Decision record produced with outcome GO, NO-GO, or DEFER | yes |

## 8. Agent Boundaries

### Always (without asking)
- Keep the evaluation offline and deterministic.
- Read [[constitution]] and the sibling [[fsrs-7-crate-migration/spec|crate migration spec]] first.
- Report same-day and multi-day metrics separately.

### Ask First
- Adding any dependency, even dev-only.
- Changing the persisted `profile.json` schema (belongs to a GO follow-up, not this evaluation).
- Using real user profile data as a corpus.

### Never
- Modify scheduler source, manifests, or lockfiles as part of the evaluation.
- Send review data over the network or run parameter training that requires it.
- Declare GO without pre-declared criteria (FR-006).

## 9. Risks

| Risk | Impact | Probability | Mitigation |
|------|--------|-------------|------------|
| Existing review history cannot be converted faithfully to FSRS-7 state | high | high | Enumerate migration options (FR-007); prefer a reset-or-replay choice the learner can understand; document in CHANGELOG as a breaking change (pre-1.0, no back-compat required). |
| Sub-day intervals conflict with `Scheduler` due selection and daily quests | medium | medium | Assess under FR-005 before any GO. |
| No real per-review log exists, so the corpus is synthetic and may not reflect real learners | medium | high | Treat synthetic-only results as weaker evidence; prefer DEFER over GO. |
| Upstream benchmark gain does not transfer to the trainer's rating mapping | medium | medium | Measure on the trainer's own mapping (FR-003). |
| Silent default change in `FSRS::new(&[])` selects FSRS-7 unintentionally | medium | medium | Pin the model explicitly (FR-009), checked in the prerequisite migration. |
| Invalid `FSRS_PARAMS[20]` read yields wrong retrievability under FSRS-7 | high | certain if unaddressed | Use `FSRS::current_retrievability` (FR-008). |

## 10. Open Questions

> [!question] Unresolved
> - Closed 2026-11-12: a per-review log is captured going forward by [[review-event-log/spec]]; existing history before capture is not reconstructable. The DEFER of section 11 is re-run on that corpus.
> - Closed 2026-11-11: trainer attempt to FSRS rating and recall-outcome mapping is defined in [[fsrs-review-rating-and-session/spec]] (FR-003 pointer).
> - Closed 2026-11-11 (user decision D-437): GO margin 5% relative log-loss on same-day reviews, multi-day tolerance 1% worse (FR-006), corpus validity per FR-011.
> - [NEEDS CLARIFICATION: Should within-session resurfacing of a card be a product goal, or is day-level due sufficient with FSRS-7 used only for better stability estimates?]
> - [NEEDS CLARIFICATION: Preferred migration for existing profiles (reset vs. replay vs. approximate).]
> - [NEEDS CLARIFICATION: Startup-time baseline for NFR-003.]

## 11. Decision Record (2026-11-12)

> [!important] Outcome
> **DEFER.** The corpus is valid by FR-011 but SYNTHETIC only, and the elapsed form used for `LL7` was not declared before the numbers were seen (the first reading of FR-006 was ambiguous, and the clarification was written after the results). A GO resting on that post-hoc choice is not a valid adoption basis. Sensitivity results are kept: fractional elapsed is NO-GO, whole-day elapsed would pass both bars. The model switch is not adopted and nothing is implemented.

Tool and corpus (FR-012, `examples/fsrs_model_eval.rs`, seeded, two runs identical): 5 seeds x 1,500 cards x 10 reviews from a model-neutral generator (stretched-exponential forgetting `0.9^((t/s)^0.8)` with hidden stability: success gain, failure shrink, lognormal noise; 55% same-day gaps of 1 minute to 12 hours, 45% multi-day gaps of 1 to 60 days; 2% of timestamps skewed backwards). Ratings use the trainer mapping of FR-003. Models: FSRS-6 with default parameters and whole-day elapsed (as shipped); FSRS-7 with default parameters, once with whole-day elapsed and once with fractional elapsed days. Retrievability is read through `FSRS::current_retrievability` for every model (FR-008 confirmed: no `FSRS_PARAMS[20]` indexing). Metric: mean log-loss, probabilities clamped to [1e-6, 1-1e-6].

Corpus validity (FR-011): V1 36,535 scored same-day and 30,392 scored multi-day events (pass); V2 the same verdict on all 5 seeds for each form (pass); V3 0.76% of events excluded (pass); V4 generator neither FSRS-6 nor FSRS-7 (pass by construction). The corpus satisfies FR-011, so DEFER here does not come from FR-011 but from the decision of 2026-11-12: the elapsed form was not declared in advance and the evidence is synthetic only (FR-006 clarification).

| Model and elapsed form | Same-day log-loss | Multi-day log-loss | Same-day gain vs FSRS-6 | Multi-day vs FSRS-6 | FR-006 verdict |
|------------------------|-------------------|--------------------|-------------------------|---------------------|----------------|
| FSRS-6, whole-day (shipped) | 0.7215 | 1.0554 | baseline | baseline | baseline |
| FSRS-7, whole-day elapsed | 0.2443 | 0.9562 | 66% better | 9.4% better | would pass both bars on every seed (sensitivity, not a verdict) |
| FSRS-7, fractional elapsed | 0.1964 | 1.1035 | 72.8% better | 4.6% worse (fails the 1% tolerance) | would fail on every seed (sensitivity, not a verdict) |

Why no form is the verdict form: the first reading of FR-006 did not say how elapsed time reaches `LL7`, and the example printed the fractional form as primary. The whole-day form is the one the current scheduler feeds and needs no change to due selection, daily quests or the stored interval type, while the fractional form needs the sub-day design of FR-005 (not evaluated); that argument was made after the results, so it is the rule for the NEXT run (FR-006), not a basis for this one.

Caveats that bound the conclusion:
- The form clarification was written after the numbers were seen; choosing the whole-day form afterwards would be post-hoc, so both rows stay as sensitivity and neither is a verdict (decision of 2026-11-12).
- Synthetic evidence only; the risk table of section 9 prefers DEFER over GO on synthetic-only evidence, and this record follows that rule.
- FSRS-6 default parameters score worse than chance on this generator's same-day events (0.7215 is above ln 2), so most of the same-day gain measures how well FSRS-7 defaults fit this generator, not a real-learner effect.
- FR-005 (sub-day due selection and quests) and FR-007 (migration options) were not evaluated numerically: `profile.json` stores state, not a review log, so replay of existing history is impossible for current users. FR-009: `FSRS::new(&[])` selects the FSRS-7 defaults, so any follow-up pins the parameter table explicitly.

Follow-up (2026-11-12 design: capture #638, example verdict form and `--log` mode #639, re-run decision #640): (1) #627, the follow-up issue to collect a real per-review-log corpus (the trainer persists state, not a log, so capture has to be designed first) and to re-run the evaluation with the elapsed form declared in advance (FR-006: whole-day, the form the production scheduler feeds, with fractional as sensitivity), re-checking FR-011 validity; (2) no adoption spec and no scheduler change until that re-run gives GO; (3) the fractional (sub-day) form failed the multi-day tolerance on the synthetic corpus and is not pursued unless a real corpus shows it within tolerance.

> [!important] Re-run protocol (declared 2026-11-12, before any real-corpus run)
> The next evaluation runs on a real review-event log only (`review_log.jsonl`, defined in [[review-event-log/spec]]), never mixed with the synthetic corpus, and under the Ask-First rule of section 8. Verdict form: FSRS-7 default parameters fed whole-day elapsed, `floor(gap / 86,400 s)`, the same truncation the shipped scheduler applies (`num_days()`); FSRS-7 fed fractional days is a sensitivity result and is not averaged in. Baseline: FSRS-6 default parameters, whole-day elapsed. Every model's prediction is scored at the fractional gap (FSRS-7 with `FSRS::current_retrievability`, FSRS-6 as amended below); same-day means a gap under 1.0 day. The FR-006 thresholds apply unchanged. FR-011 applies with two adaptations for real data: V2 requires the same verdict on the full corpus and on each of 5 command-level bootstrap resamples with seeds fixed in the example before the run (any disagreement is DEFER); V4 is satisfied because outcomes are real recalls, and the record states that review timing was chosen by the FSRS-6 scheduler. Out-of-order and malformed log lines count toward V3. The record names the `fsrs` crate version and the example commit. Until the log reaches V1, the outcome stays DEFER.

> [!note] Implemented 2026-12-22 (#639)
> `examples/fsrs_model_eval.rs` takes the verdict from the declared whole-day form, reports fractional elapsed as sensitivity, and judges a recorded log with `--log <path>` and 5 command-level bootstrap resamples. A line torn inside a multi-byte character counts as malformed.
>
> **Amended 2026-12-23 (#786), declared before the re-run**: the FSRS-6 prediction is `(1 + factor * t / S)^decay` with `decay = -w[20]`, `factor = 0.9^(1/decay) - 1` and `t` the unrounded gap in days. Stored state updates and the elapsed forms above are unchanged. Before scoring, the example compares this function with `FSRS::current_retrievability` at whole-day gaps over several stabilities and exits with an error on a mismatch. The FSRS-6 same-day log-loss, the same-day gains and the same-day verdict cells of the 2026-11-12 table above came from whole-day rounding of the FSRS-6 gap and are superseded by the re-run below. The outcome stays DEFER.
>
> **Resolved (#786)**: in `fsrs` 7.0.0 the FSRS-6 retrievability rounds the gap to whole days, so a same-day gap under 12 hours was scored as certain recall. The amendment above removes this from the evaluation.

> [!important] Synthetic re-run (2026-12-23, `fsrs` 7.0.0, example commit a0556a8)
> Same synthetic corpus and validity results as above (36,535 same-day and 30,392 multi-day events, 0.76% excluded), two runs identical. Gain is `gain_same` of FR-006; the multi-day ratio is `LL7_multi / LL6_multi`.
>
> | Model and elapsed form | Same-day log-loss | Multi-day log-loss | Same-day gain vs FSRS-6 | Multi-day ratio |
> |------------------------|-------------------|--------------------|-------------------------|-----------------|
> | FSRS-6, whole-day state, fractional scoring | 0.2016 | 1.0519 | baseline | baseline |
> | FSRS-7, whole-day elapsed | 0.2443 | 0.9562 | -21.18% | 0.9090 |
> | FSRS-7, fractional elapsed | 0.1964 | 1.1035 | 2.57% | 1.0491 |
>
> FR-006 computes NO-GO for both forms on each of the 5 seeds and in aggregate (the whole-day form passed both bars before the fix). The recorded outcome stays **DEFER**: the evidence is synthetic only. No scheduler change.

## 12. See Also

- [[constitution]] — project principles
- [[MOC-specs]] — all specifications
- [[fsrs-7-crate-migration/spec|FSRS-7 crate migration]] — prerequisite mechanical bump
- [[fsrs-proptest-coverage-gap/README|FSRS scheduler proptest coverage gap]] — related scheduler test coverage
- [fsrs-rs v7.0.0 release notes](`https://github.com/open-spaced-repetition/fsrs-rs/releases/tag/v7.0.0`)
