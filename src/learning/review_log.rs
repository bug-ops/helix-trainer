//! Review-event log: the event type and its parser, without I/O.

use std::io::BufRead;

/// One recorded practice attempt.
#[derive(Debug)]
pub struct ReviewEvent {
    _private: (),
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
pub fn parse_review_log(_log: impl BufRead) -> ParsedReviewLog {
    todo!()
}
