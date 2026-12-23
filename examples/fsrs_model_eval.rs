//! Offline FSRS-6 versus FSRS-7 evaluation (#437, #639).
//!
//! Replays the same review sequences through the FSRS-6 default parameters and
//! the FSRS-7 default parameters, scores every predicted retrievability against
//! the recalled-or-forgotten outcome with log-loss, separately for same-day
//! reviews (under one day since the previous review) and multi-day reviews, and
//! applies the decision rule fixed in the fsrs-7-model-adoption spec (FR-006,
//! FR-011). The verdict is stated for the elapsed form declared there,
//! [`VERDICT_FORM`]; the other form is reported as a sensitivity.
//!
//! Every prediction is scored at the fractional gap. For FSRS-6 the crate rounds
//! the gap to whole days, so the tool evaluates the curve itself and first checks
//! it against the crate at whole-day gaps (section 11, #786).
//!
//! Without arguments the corpus is synthetic: the outcome generator is neither
//! FSRS-6 nor FSRS-7, the learner's true recall follows a stretched-exponential
//! forgetting curve with a hidden stability that grows on success, shrinks on
//! failure and carries seeded noise.
//!
//! With `--log` the corpus is a recorded `review_log.jsonl` and nothing else
//! (re-run protocol of section 11). Everything is seeded and offline; no network
//! is used.
//!
//! Run with: `cargo run --release --example fsrs_model_eval`
//! or `cargo run --release --example fsrs_model_eval -- --log <path>`

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "the model API takes f32 and u32 days, and the corpus is a few thousand events"
)]

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use fsrs::{DEFAULT_PARAMETERS, FSRS, FSRS6_DEFAULT_PARAMETERS, MemoryState};
use helix_trainer::learning::Rating;
use helix_trainer::learning::review_log::{
    MAX_REVIEW_LOG_FILE_SIZE, ParsedReviewLog, ReviewEvent, parse_review_log,
};
use helix_trainer::security::CappedReadError;
use helix_trainer::security::path_validator::read_capped;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

const SEEDS: [u64; 5] = [0x437_0001, 0x437_0002, 0x437_0003, 0x437_0004, 0x437_0005];
/// Seeds of the command-level bootstrap resamples of a recorded log, fixed before any run.
const BOOTSTRAP_SEEDS: [u64; 5] = [0x639_0001, 0x639_0002, 0x639_0003, 0x639_0004, 0x639_0005];
const SECONDS_PER_DAY: f64 = 86_400.0;
const CARDS_PER_SEED: usize = 1_500;
const REVIEWS_PER_CARD: usize = 10;
/// Probability that a timestamp is skewed back into the past.
const SKEW_PROBABILITY: f64 = 0.02;
const DESIRED_RETENTION: f32 = 0.9;
const LOG_LOSS_EPS: f64 = 1e-6;
/// Where the FSRS-6 curve is compared with the crate, which is exact at whole days.
const CHECK_STABILITIES: [f32; 6] = [0.1, 0.5, 2.0, 10.0, 100.0, 1000.0];
const CHECK_DAYS: [f32; 6] = [0.0, 1.0, 2.0, 7.0, 30.0, 365.0];
const CHECK_TOLERANCE: f32 = 1e-6;

/// FR-006: the elapsed form declared before a run, the one the production scheduler feeds.
const VERDICT_FORM: Elapsed = Elapsed::Whole;
/// The other form, reported but never part of the verdict.
const SENSITIVITY_FORM: Elapsed = Elapsed::Fractional;

/// FR-006: relative same-day log-loss gain needed for GO.
const GO_SAME_DAY_GAIN: f64 = 0.05;
/// FR-006: tolerated relative multi-day log-loss loss.
const GO_MULTI_DAY_TOLERANCE: f64 = 1.01;
/// FR-011 V1.
const MIN_EVENTS_PER_GROUP: usize = 5_000;
/// FR-011 V3.
const MAX_EXCLUDED_SHARE: f64 = 0.10;

#[derive(Clone, Copy)]
struct Event {
    /// When the review happened, in the corpus's time unit.
    at: f64,
    rating: Rating,
}

/// The review sequences of a corpus, one per card.
struct Corpus {
    cards: Vec<Vec<Event>>,
    /// How many units of [`Event::at`] make a day.
    units_per_day: f64,
}

/// Standard normal sample by the Box-Muller transform.
fn normal(rng: &mut StdRng) -> f64 {
    let u1: f64 = rng.random::<f64>().max(f64::MIN_POSITIVE);
    let u2: f64 = rng.random();
    (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
}

/// A value log-uniform between `low` and `high`.
fn log_uniform(rng: &mut StdRng, low: f64, high: f64) -> f64 {
    (low.ln() + rng.random::<f64>() * (high.ln() - low.ln())).exp()
}

/// The trainer's attempt-to-rating mapping (fsrs-review-rating-and-session
/// FR-004..FR-006): failure is Again; success is Easy up to a duration ratio
/// of 1.5, Good up to 3.0 and Hard beyond.
fn rating_of(success: bool, ratio: f64) -> Rating {
    match (success, ratio) {
        (false, _) => Rating::Again,
        (true, r) if r <= 1.5 => Rating::Easy,
        (true, r) if r <= 3.0 => Rating::Good,
        (true, _) => Rating::Hard,
    }
}

/// One card's review sequence from the model-neutral generator.
fn generate_card(rng: &mut StdRng) -> Vec<Event> {
    let mut stability = log_uniform(rng, 0.1, 1.0);
    let mut at_days = rng.random::<f64>() * 30.0;
    let mut events = Vec::with_capacity(REVIEWS_PER_CARD);
    events.push(Event {
        at: at_days,
        rating: Rating::Good,
    });
    for _ in 1..REVIEWS_PER_CARD {
        let gap = if rng.random_bool(0.55) {
            log_uniform(rng, 1.0 / 1440.0, 0.5)
        } else {
            log_uniform(rng, 1.0, 60.0)
        };
        at_days += gap;
        let recall = 0.9_f64.powf((gap / stability).powf(0.8));
        let success = rng.random_bool(recall);
        let ratio = (0.4 + 0.6 * normal(rng)).exp();
        let noise = (0.15 * normal(rng)).exp();
        stability = if success {
            let gain = 1.1 + 2.0 * (1.0 - recall) * (0.5 + rng.random::<f64>());
            stability * gain * noise
        } else {
            (stability * 0.35 * noise).max(0.05)
        };
        let shown = if rng.random_bool(SKEW_PROBABILITY) {
            at_days - log_uniform(rng, 0.01, 2.0)
        } else {
            at_days
        };
        events.push(Event {
            at: shown,
            rating: rating_of(success, ratio),
        });
    }
    events
}

/// How the elapsed time reaches `FSRS::next_states`.
#[derive(Clone, Copy)]
enum Elapsed {
    /// Whole days, as the trainer passes it today.
    Whole,
    /// Fractional days.
    Fractional,
}

impl Elapsed {
    fn label(self) -> &'static str {
        match self {
            Self::Whole => "whole-day",
            Self::Fractional => "fractional-day",
        }
    }
}

/// The FSRS-6 forgetting curve at an unrounded gap.
#[derive(Clone, Copy)]
struct Fsrs6Curve {
    decay: f32,
    factor: f32,
}

impl Fsrs6Curve {
    fn new(parameters: &[f32; 21]) -> Self {
        let decay = -parameters[20];
        Self {
            decay,
            factor: 0.9_f32.powf(1.0 / decay) - 1.0,
        }
    }

    fn retrievability(self, stability: f32, days: f32) -> f32 {
        (days / stability)
            .mul_add(self.factor, 1.0)
            .powf(self.decay)
    }

    /// Fail on the first whole-day point where the curve and `fsrs` differ.
    fn check(self, fsrs: &FSRS) -> Result<(), CurveMismatch> {
        for stability in CHECK_STABILITIES {
            let memory = MemoryState {
                stability,
                difficulty: 5.0,
                stability_fast: stability,
            };
            for days in CHECK_DAYS {
                let ours = self.retrievability(stability, days);
                let theirs = fsrs.current_retrievability(memory, days);
                let agree = (ours - theirs).abs() <= CHECK_TOLERANCE;
                agree.ok_or(CurveMismatch {
                    stability,
                    days,
                    ours,
                    theirs,
                })?;
            }
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "the FSRS-6 curve differs from the crate at stability {stability}, gap {days} days: \
     {ours} against {theirs}"
)]
struct CurveMismatch {
    stability: f32,
    days: f32,
    ours: f32,
    theirs: f32,
}

/// Where the recall prediction of a model comes from.
#[derive(Clone, Copy)]
enum Prediction {
    /// `FSRS::current_retrievability`.
    Crate,
    /// Our curve: the crate rounds the FSRS-6 gap to whole days (#786).
    Fsrs6(Fsrs6Curve),
}

struct Candidate {
    name: String,
    fsrs: FSRS,
    elapsed: Elapsed,
    prediction: Prediction,
}

impl Candidate {
    fn retrievability(&self, memory: MemoryState, days: f32) -> f32 {
        match self.prediction {
            Prediction::Crate => self.fsrs.current_retrievability(memory, days),
            Prediction::Fsrs6(curve) => curve.retrievability(memory.stability, days),
        }
    }
}

#[derive(Default, Clone, Copy)]
struct Loss {
    sum: f64,
    count: usize,
}

impl Loss {
    fn add(&mut self, predicted: f64, success: bool) {
        let p = predicted.clamp(LOG_LOSS_EPS, 1.0 - LOG_LOSS_EPS);
        self.sum -= if success { p.ln() } else { (1.0 - p).ln() };
        self.count += 1;
    }

    fn mean(self) -> f64 {
        self.sum / self.count.max(1) as f64
    }

    fn merge(&mut self, other: Self) {
        self.sum += other.sum;
        self.count += other.count;
    }
}

#[derive(Default, Clone, Copy)]
struct Report {
    same_day: Loss,
    multi_day: Loss,
    excluded: usize,
    total: usize,
}

impl Report {
    fn merge(&mut self, other: &Self) {
        self.same_day.merge(other.same_day);
        self.multi_day.merge(other.multi_day);
        self.excluded += other.excluded;
        self.total += other.total;
    }
}

#[expect(
    clippy::expect_used,
    reason = "developer tool over constant inputs; a broken one must abort the run"
)]
fn replay(candidate: &Candidate, corpus: &Corpus) -> Report {
    let mut report = Report::default();
    for events in &corpus.cards {
        let mut state: Option<MemoryState> = None;
        let mut last_at: Option<f64> = None;
        for event in events {
            report.total += 1;
            let elapsed = last_at.map_or(0.0, |last| (event.at - last) / corpus.units_per_day);
            if elapsed < 0.0 {
                report.excluded += 1;
                continue;
            }
            if let Some(memory) = state {
                let predicted = f64::from(candidate.retrievability(memory, elapsed as f32));
                let group = if elapsed < 1.0 {
                    &mut report.same_day
                } else {
                    &mut report.multi_day
                };
                group.add(predicted, event.rating != Rating::Again);
            }
            let next = match candidate.elapsed {
                Elapsed::Whole => {
                    candidate
                        .fsrs
                        .next_states(state, DESIRED_RETENTION, elapsed.floor() as u32)
                }
                Elapsed::Fractional => candidate.fsrs.next_states_with_elapsed_days(
                    state,
                    DESIRED_RETENTION,
                    elapsed as f32,
                ),
            }
            .expect("next states for a valid memory state");
            state = Some(
                match event.rating {
                    Rating::Again => next.again,
                    Rating::Hard => next.hard,
                    Rating::Good => next.good,
                    Rating::Easy => next.easy,
                }
                .memory,
            );
            last_at = Some(event.at);
        }
    }
    report
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Go,
    NoGo,
}

impl Verdict {
    fn label(self) -> &'static str {
        match self {
            Self::Go => "GO",
            Self::NoGo => "NO-GO",
        }
    }
}

/// FR-006 on one corpus.
fn verdict(fsrs6: &Report, fsrs7: &Report) -> Verdict {
    let (ll6_same, ll7_same) = (fsrs6.same_day.mean(), fsrs7.same_day.mean());
    let gain_same = (ll6_same - ll7_same) / ll6_same;
    let multi_ok = fsrs7.multi_day.mean() <= GO_MULTI_DAY_TOLERANCE * fsrs6.multi_day.mean();
    if gain_same >= GO_SAME_DAY_GAIN && multi_ok {
        Verdict::Go
    } else {
        Verdict::NoGo
    }
}

/// The models compared: the shipped baseline, then FSRS-7 in the declared form and in the
/// sensitivity form.
#[derive(Clone, Copy)]
struct Compared<T> {
    baseline: T,
    declared: T,
    sensitivity: T,
}

impl<T> Compared<T> {
    fn map<U>(&self, mut f: impl FnMut(&T) -> U) -> Compared<U> {
        Compared {
            baseline: f(&self.baseline),
            declared: f(&self.declared),
            sensitivity: f(&self.sensitivity),
        }
    }
}

#[expect(
    clippy::expect_used,
    reason = "developer tool over constant inputs; a broken one must abort the run"
)]
fn candidates() -> Result<Compared<Candidate>, CurveMismatch> {
    let fsrs7 = |elapsed: Elapsed| Candidate {
        name: format!("FSRS-7 default, {} elapsed", elapsed.label()),
        fsrs: FSRS::new(&DEFAULT_PARAMETERS).expect("FSRS-7 defaults"),
        elapsed,
        prediction: Prediction::Crate,
    };
    let fsrs6 = FSRS::new(&FSRS6_DEFAULT_PARAMETERS).expect("FSRS-6 defaults");
    let curve = Fsrs6Curve::new(&FSRS6_DEFAULT_PARAMETERS);
    curve.check(&fsrs6)?;
    Ok(Compared {
        baseline: Candidate {
            name: "FSRS-6 default, whole-day elapsed (as shipped)".to_string(),
            fsrs: fsrs6,
            elapsed: Elapsed::Whole,
            prediction: Prediction::Fsrs6(curve),
        },
        declared: fsrs7(VERDICT_FORM),
        sensitivity: fsrs7(SENSITIVITY_FORM),
    })
}

/// Replay `corpus` through every model, printing one line each under `title`.
fn evaluate(title: &str, candidates: &Compared<Candidate>, corpus: &Corpus) -> Compared<Report> {
    let reports = candidates.map(|candidate| replay(candidate, corpus));
    println!("{title}");
    for (candidate, report) in [
        (&candidates.baseline, &reports.baseline),
        (&candidates.declared, &reports.declared),
        (&candidates.sensitivity, &reports.sensitivity),
    ] {
        println!(
            "  {:<48} same-day LL {:.4} (n={})  multi-day LL {:.4} (n={})  excluded {}/{}",
            candidate.name,
            report.same_day.mean(),
            report.same_day.count,
            report.multi_day.mean(),
            report.multi_day.count,
            report.excluded,
            report.total,
        );
    }
    println!(
        "  verdict: {} (sensitivity, {} elapsed: {})",
        verdict(&reports.baseline, &reports.declared).label(),
        SENSITIVITY_FORM.label(),
        verdict(&reports.baseline, &reports.sensitivity).label()
    );
    reports
}

/// The FR-011 conditions that depend on the corpus.
struct Validity {
    same_day_events: usize,
    multi_day_events: usize,
    same_verdict: bool,
    excluded_share: f64,
}

/// Print the validity conditions, the metrics over `totals` and the decision.
fn decide(
    validity: &Validity,
    model_neutral: &str,
    candidates: &Compared<Candidate>,
    totals: &Compared<Report>,
) {
    let v1 = validity.same_day_events >= MIN_EVENTS_PER_GROUP
        && validity.multi_day_events >= MIN_EVENTS_PER_GROUP;
    let v3 = validity.excluded_share <= MAX_EXCLUDED_SHARE;

    println!("\ncorpus validity (FR-011)");
    println!(
        "  V1 events: same-day {}, multi-day {} (need {MIN_EVENTS_PER_GROUP} each): {v1}",
        validity.same_day_events, validity.multi_day_events
    );
    println!("  V2 same verdict everywhere: {}", validity.same_verdict);
    println!(
        "  V3 excluded {:.2}% (max {:.0}%): {v3}",
        validity.excluded_share * 100.0,
        MAX_EXCLUDED_SHARE * 100.0
    );
    println!("  V4 {model_neutral}");

    let outcome = if v1 && validity.same_verdict && v3 {
        verdict(&totals.baseline, &totals.declared).label()
    } else {
        "DEFER"
    };
    println!("\naggregate");
    for (candidate, report) in [
        (&candidates.baseline, &totals.baseline),
        (&candidates.declared, &totals.declared),
        (&candidates.sensitivity, &totals.sensitivity),
    ] {
        println!(
            "  {:<48} same-day LL {:.4}  multi-day LL {:.4}",
            candidate.name,
            report.same_day.mean(),
            report.multi_day.mean()
        );
    }
    for (form, report) in [
        (VERDICT_FORM, &totals.declared),
        (SENSITIVITY_FORM, &totals.sensitivity),
    ] {
        let gain = (totals.baseline.same_day.mean() - report.same_day.mean())
            / totals.baseline.same_day.mean();
        println!(
            "  {} elapsed: gain_same {:.2}%  LL7_multi/LL6_multi {:.4}",
            form.label(),
            gain * 100.0,
            report.multi_day.mean() / totals.baseline.multi_day.mean()
        );
    }
    println!("\nDECISION ({} elapsed): {outcome}", VERDICT_FORM.label());
}

fn run_synthetic() -> Result<(), CurveMismatch> {
    let candidates = candidates()?;
    let mut totals = candidates.map(|_| Report::default());
    let mut verdicts = Vec::new();

    for seed in SEEDS {
        let mut rng = StdRng::seed_from_u64(seed);
        let corpus = Corpus {
            cards: (0..CARDS_PER_SEED)
                .map(|_| generate_card(&mut rng))
                .collect(),
            units_per_day: 1.0,
        };
        let reports = evaluate(&format!("seed {seed:#x}"), &candidates, &corpus);
        verdicts.push(verdict(&reports.baseline, &reports.declared));
        totals.baseline.merge(&reports.baseline);
        totals.declared.merge(&reports.declared);
        totals.sensitivity.merge(&reports.sensitivity);
    }

    let validity = Validity {
        same_day_events: totals.baseline.same_day.count,
        multi_day_events: totals.baseline.multi_day.count,
        same_verdict: verdicts.windows(2).all(|pair| pair[0] == pair[1]),
        excluded_share: totals.baseline.excluded as f64 / totals.baseline.total.max(1) as f64,
    };
    decide(
        &validity,
        "generator neither FSRS-6 nor FSRS-7",
        &candidates,
        &totals,
    );
    println!("synthetic evidence only: adoption needs the run on a recorded log (section 11)");
    Ok(())
}

/// One card per command, its events in the order they were logged.
fn cards_of(events: &[ReviewEvent]) -> Result<Vec<Vec<Event>>, jiff::Error> {
    let mut cards = BTreeMap::<&str, Vec<Event>>::new();
    for event in events {
        let at: jiff::Timestamp = event.at().to_string().parse()?;
        cards
            .entry(event.command().as_str())
            .or_default()
            .push(Event {
                at: at.as_second() as f64,
                rating: event.rating(),
            });
    }
    Ok(cards.into_values().collect())
}

/// As many cards as `cards` has, drawn from it with replacement.
fn resample(cards: &[Vec<Event>], seed: u64) -> Vec<Vec<Event>> {
    let mut rng = StdRng::seed_from_u64(seed);
    (0..cards.len())
        .map(|_| cards[rng.random_range(0..cards.len())].clone())
        .collect()
}

fn read_log(path: &Path) -> Result<ParsedReviewLog, CappedReadError> {
    let bytes = match read_capped(path, MAX_REVIEW_LOG_FILE_SIZE) {
        Ok(text) => text.into_bytes(),
        // A line torn inside a character is one malformed line, not an unreadable log
        Err(CappedReadError::InvalidUtf8(error)) => error.into_bytes(),
        Err(error) => return Err(error),
    };
    Ok(parse_review_log(bytes.as_slice()))
}

fn run_log(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let ParsedReviewLog { events, malformed } = read_log(path)?;
    let corpus = Corpus {
        cards: cards_of(&events)?,
        units_per_day: SECONDS_PER_DAY,
    };
    println!(
        "review log: {} events, {} commands, {malformed} malformed lines",
        events.len(),
        corpus.cards.len()
    );
    println!("review timing was chosen by the FSRS-6 scheduler");

    let candidates = candidates()?;
    let full = evaluate("full corpus", &candidates, &corpus);
    let expected = verdict(&full.baseline, &full.declared);
    let mut same_verdict = true;
    for seed in BOOTSTRAP_SEEDS {
        let resampled = Corpus {
            cards: resample(&corpus.cards, seed),
            units_per_day: corpus.units_per_day,
        };
        let reports = evaluate(&format!("resample {seed:#x}"), &candidates, &resampled);
        same_verdict &= verdict(&reports.baseline, &reports.declared) == expected;
    }

    let lines = full.baseline.total + malformed;
    let validity = Validity {
        same_day_events: full.baseline.same_day.count,
        multi_day_events: full.baseline.multi_day.count,
        same_verdict,
        excluded_share: (full.baseline.excluded + malformed) as f64 / lines.max(1) as f64,
    };
    decide(&validity, "outcomes are real recalls", &candidates, &full);
    Ok(())
}

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let result = match (args.next(), args.next(), args.next()) {
        (None, ..) => run_synthetic().map_err(Into::into),
        (Some(flag), Some(path), None) if flag == "--log" => run_log(Path::new(&path)),
        _ => {
            eprintln!("usage: fsrs_model_eval [--log <review_log.jsonl>]");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("cannot evaluate: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fsrs6() -> FSRS {
        FSRS::new(&FSRS6_DEFAULT_PARAMETERS).unwrap()
    }

    #[test]
    fn a_same_day_gap_is_not_certain_recall() {
        let curve = Fsrs6Curve::new(&FSRS6_DEFAULT_PARAMETERS);

        let predicted = curve.retrievability(1.0, 1.0 / 24.0);

        assert!(predicted < 1.0, "{predicted}");
        assert!(curve.check(&fsrs6()).is_ok());
    }

    #[test]
    fn a_curve_that_differs_from_the_crate_is_refused() {
        let mut parameters = FSRS6_DEFAULT_PARAMETERS;
        parameters[20] += 0.01;

        assert!(Fsrs6Curve::new(&parameters).check(&fsrs6()).is_err());
    }

    #[test]
    fn a_line_torn_inside_a_character_is_one_malformed_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("review_log.jsonl");
        let event = br#"{"at":"2026-01-15T12:00:00Z","command":"d","rating":"good"}"#;
        // Cut after the first of the two bytes of a non-ASCII character
        let mut torn = br#"{"at":"2026-01-15T12:00:01Z","command":""#.to_vec();
        torn.push(0xc3);
        std::fs::write(&path, [event.as_slice(), &torn, event, b""].join(&b'\n')).unwrap();

        let parsed = read_log(&path).unwrap();

        assert_eq!(parsed.events.len(), 2);
        assert_eq!(parsed.malformed, 1);
    }
}
