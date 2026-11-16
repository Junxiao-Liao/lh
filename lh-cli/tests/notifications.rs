#![allow(clippy::unwrap_used, clippy::expect_used)]

use lh_cli::notifications::{MIN_INTERVAL_MS, should_notify};

#[test]
fn notifications_are_opt_in() {
    assert!(!should_notify(false, false, None, 1000));
    assert!(should_notify(true, false, None, 1000));
}

#[test]
fn notifications_are_suppressed_while_focused() {
    assert!(!should_notify(true, true, None, 1000));
}

#[test]
fn notifications_are_rate_limited() {
    assert!(should_notify(true, false, Some(0), MIN_INTERVAL_MS));
    assert!(!should_notify(true, false, Some(0), MIN_INTERVAL_MS - 1));
    assert!(should_notify(true, false, Some(0), MIN_INTERVAL_MS + 1));
}