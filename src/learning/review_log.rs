//! Review-event log: one small, model-neutral record per practice attempt.
//!
//! The tracker creates the events and buffers them until the next profile save hands them to
//! the storage layer. This module does no I/O: it holds the event type, the buffer and the
//! parser that an offline evaluation uses to read the log back.

use std::io::BufRead;

use serde::{Deserialize, Serialize};

use super::Rating;
use crate::ids::CommandId;
use crate::limits::MAX_PENDING_REVIEW_EVENTS;
pub use crate::limits::MAX_REVIEW_LOG_FILE_SIZE;
use crate::time::Timestamp;

/// One recorded practice attempt: when, which command, and how well it went.
///
/// Nothing model-derived is stored, so a log can be replayed under any scheduling model. Only
/// the [`PerformanceTracker`](super::PerformanceTracker) creates events; reading a log back
/// goes through [`parse_review_log`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewEvent {
    at: Timestamp,
    command: CommandId,
    rating: Rating,
}

impl ReviewEvent {
    /// The event for an attempt at `now`, kept at second resolution.
    pub(crate) fn new(now: Timestamp, command: CommandId, rating: Rating) -> Self {
        Self {
            at: now.truncated_to_seconds(),
            command,
            rating,
        }
    }

    /// When the attempt was recorded, in whole seconds.
    #[must_use]
    pub fn at(&self) -> Timestamp {
        self.at
    }

    /// The command that was attempted.
    #[must_use]
    pub fn command(&self) -> &CommandId {
        &self.command
    }

    /// The rating the attempt earned; recall failed exactly when it is [`Rating::Again`].
    #[must_use]
    pub fn rating(&self) -> Rating {
        self.rating
    }
}

/// Outcome of reading a review log.
#[derive(Debug)]
pub struct ParsedReviewLog {
    /// Valid events in file order.
    pub events: Vec<ReviewEvent>,
    /// Number of lines that could not be parsed.
    pub malformed: usize,
}

/// Parses a JSON Lines review log, counting malformed lines instead of failing.
///
/// A line torn by a crash is one such line. A read error ends the log and counts as one.
///
/// # Examples
///
/// ```
/// use helix_trainer::learning::review_log::parse_review_log;
///
/// let log = "{\"at\":\"2026-01-15T12:00:00Z\",\"command\":\"d\",\"rating\":\"good\"}\n{\"at\":";
/// let parsed = parse_review_log(log.as_bytes());
///
/// assert_eq!(parsed.events.len(), 1);
/// assert_eq!(parsed.events[0].command().as_str(), "d");
/// assert_eq!(parsed.malformed, 1);
/// ```
pub fn parse_review_log(log: impl BufRead) -> ParsedReviewLog {
    let mut parsed = ParsedReviewLog {
        events: Vec::new(),
        malformed: 0,
    };
    for line in log.split(b'\n') {
        let Ok(line) = line else {
            parsed.malformed = parsed.malformed.saturating_add(1);
            break;
        };
        match serde_json::from_slice(&line) {
            Ok(event) => parsed.events.push(event),
            Err(_) => parsed.malformed = parsed.malformed.saturating_add(1),
        }
    }
    parsed
}

/// Events waiting for the next profile save, bounded so a profile that is never saved cannot
/// grow them without limit.
#[derive(Debug, Clone, Default)]
pub(super) struct PendingReviews {
    events: Vec<ReviewEvent>,
    dropped: usize,
}

impl PendingReviews {
    /// Buffer `event`, or count it as dropped when the buffer is full.
    pub(super) fn push(&mut self, event: ReviewEvent) {
        if self.events.len() < MAX_PENDING_REVIEW_EVENTS {
            self.events.push(event);
            return;
        }
        if self.dropped == 0 {
            tracing::warn!(
                capacity = MAX_PENDING_REVIEW_EVENTS,
                "review log buffer is full; further events are dropped until the next save"
            );
        }
        self.dropped = self.dropped.saturating_add(1);
    }

    /// Hand over the buffered events, oldest first.
    pub(super) fn take(&mut self) -> Vec<ReviewEvent> {
        std::mem::take(&mut self.events)
    }

    /// Put back events a save could not take, ahead of any recorded since.
    pub(super) fn restore(&mut self, mut events: Vec<ReviewEvent>) {
        events.append(&mut self.events);
        self.events = events;
        self.dropped = self
            .dropped
            .saturating_add(self.events.len().saturating_sub(MAX_PENDING_REVIEW_EVENTS));
        self.events.truncate(MAX_PENDING_REVIEW_EVENTS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::cid;
    use std::assert_matches;

    fn event(command: &str, rating: Rating) -> ReviewEvent {
        let now = "2026-01-15T23:00:00.750Z".parse().unwrap();
        ReviewEvent::new(now, cid(command), rating)
    }

    #[test]
    fn every_rating_round_trips_in_snake_case() {
        for (rating, name) in [
            (Rating::Again, "again"),
            (Rating::Hard, "hard"),
            (Rating::Good, "good"),
            (Rating::Easy, "easy"),
        ] {
            let line = serde_json::to_string(&event("d", rating)).unwrap();

            assert_eq!(
                line,
                format!(r#"{{"at":"2026-01-15T23:00:00Z","command":"d","rating":"{name}"}}"#)
            );
            let parsed = parse_review_log(line.as_bytes());
            assert_eq!(parsed.events, [event("d", rating)]);
        }
    }

    #[test]
    fn a_line_that_is_not_an_event_is_counted_and_skipped() {
        let good = serde_json::to_string(&event("d", Rating::Good)).unwrap();
        let mut log = Vec::new();
        for line in [
            good.as_bytes(),
            br#"{"at":"2026-01-15T23:00:00Z","command":"3d","rating":"good"}"#,
            b"",
            &[0xff, 0xfe],
            good.as_bytes(),
        ] {
            log.extend_from_slice(line);
            log.push(b'\n');
        }

        let parsed = parse_review_log(log.as_slice());

        assert_eq!(parsed.events.len(), 2);
        assert_eq!(parsed.malformed, 3);
    }

    #[test]
    fn an_empty_log_has_no_events() {
        let parsed = parse_review_log(&b""[..]);

        assert_matches!(
            parsed,
            ParsedReviewLog { events, malformed: 0 } if events.is_empty()
        );
    }

    #[test]
    fn the_pending_buffer_keeps_the_oldest_events_up_to_its_capacity() {
        let mut pending = PendingReviews::default();
        for _ in 0..MAX_PENDING_REVIEW_EVENTS {
            pending.push(event("d", Rating::Good));
        }
        pending.push(event("x", Rating::Good));
        let taken = pending.take();
        assert_eq!(taken.len(), MAX_PENDING_REVIEW_EVENTS);
        assert!(taken.iter().all(|e| e.command() == &cid("d")));

        pending.push(event("x", Rating::Good));
        pending.restore(taken);

        let restored = pending.take();
        assert_eq!(restored.len(), MAX_PENDING_REVIEW_EVENTS);
        assert!(restored.iter().all(|e| e.command() == &cid("d")));
    }

    #[test]
    fn restored_events_come_before_newer_ones() {
        let mut pending = PendingReviews::default();
        pending.push(event("x", Rating::Good));

        pending.restore(vec![event("d", Rating::Good)]);

        let commands: Vec<_> = pending.take().iter().map(|e| e.command().clone()).collect();
        assert_eq!(commands, [cid("d"), cid("x")]);
    }
}
