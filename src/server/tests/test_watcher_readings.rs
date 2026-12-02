use super::*;
use std::time::{Duration, Instant};
use watcher::{Readings, WatchTimings};

/// The instant `seconds` after `start`.
fn at(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

#[test]
fn test_readings_first_is_a_baseline() {
    // given
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut readings = Readings::default();

    // when the first reading is followed by the same value
    // then nothing is sent
    assert!(!readings.succeeded(7, at(start, 0), &timings));
    assert!((1..10).all(|seconds| !readings.succeeded(7, at(start, seconds), &timings)));
}

#[test]
fn test_readings_reopen_after_three_failures() {
    // given a connection that has read once
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut readings = Readings::default();
    assert!(!readings.succeeded(7, at(start, 0), &timings));

    // when three readings in a row fail
    // then the third gives up on the connection
    assert!(!readings.failed());
    assert!(!readings.failed());
    assert!(readings.failed());
}

#[test]
fn test_readings_success_resets_failures() {
    // given two failures
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut readings = Readings::default();
    assert!(!readings.failed());
    assert!(!readings.failed());

    // when a reading succeeds in between
    assert!(!readings.succeeded(7, at(start, 0), &timings));

    // then the count starts again
    assert!(!readings.failed());
    assert!(!readings.failed());
    assert!(readings.failed());
}

#[test]
fn test_readings_report_after_reopening() {
    // given a connection given up on after three failures
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut readings = Readings::default();
    assert!(!readings.succeeded(7, at(start, 0), &timings));
    assert!((0..3).filter(|_| readings.failed()).count() == 1);

    // when the new connection's first reading, on a counter of its own, comes
    // then it counts as a change, which covers whatever the failures hid
    assert!(!readings.succeeded(1, at(start, 4), &timings));
    assert!(!readings.succeeded(1, at(start, 5), &timings));
    assert!(readings.succeeded(1, at(start, 6), &timings));
}

#[test]
fn test_readings_warn_once_per_connect_streak() {
    // given
    let mut readings = Readings::default();

    // when connecting keeps failing
    // then only the first failure warns
    assert!(readings.connect_failed());
    assert!(!readings.connect_failed());
    assert!(!readings.connect_failed());

    // and once a connection has opened, the next streak warns again
    readings.connected();
    assert!(readings.connect_failed());
}

#[test]
fn test_readings_reset_forgets_everything() {
    // given a connection given up on, and a change pending
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut readings = Readings::default();
    assert!(!readings.succeeded(7, at(start, 0), &timings));
    assert!(!readings.succeeded(8, at(start, 1), &timings));
    assert!((0..3).filter(|_| readings.failed()).count() == 1);

    // when the last page leaves
    readings.reset();

    // then the next page starts from a baseline, with nothing to send
    assert!((2..40).all(|seconds| !readings.succeeded(1, at(start, seconds), &timings)));
}
