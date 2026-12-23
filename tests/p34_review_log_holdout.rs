//! Holdout for #638. Separate target: it needs `learning::review_log`.

use helix_trainer::learning::review_log::parse_review_log;

#[test]
fn test_638_torn_and_malformed_lines_are_counted_not_fatal() {
    let good = r#"{"at":"2026-01-15T23:00:00Z","command":"d","rating":"good"}"#;
    let log = format!("{good}\nnot json\n{good}\n{}", &good[..20]);

    let parsed = parse_review_log(log.as_bytes());

    assert_eq!(parsed.events.len(), 2);
    assert_eq!(parsed.malformed, 2);
}
