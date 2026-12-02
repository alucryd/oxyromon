use super::*;
use std::time::{Duration, Instant};
use watcher::{Batch, WatchTimings};

/// The instant `seconds` after `start`.
fn at(start: Instant, seconds: u64) -> Instant {
    start + Duration::from_secs(seconds)
}

#[test]
fn test_batch_waits_for_writes_to_stop() {
    // given
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut batch = Batch::default();

    // when a change is followed by quiet
    // then one send, once writes have stopped for 2 s, and nothing after
    assert!(!batch.tick(true, at(start, 0), &timings));
    assert!(!batch.tick(false, at(start, 1), &timings));
    assert!(batch.tick(false, at(start, 2), &timings));
    assert!(!batch.tick(false, at(start, 3), &timings));
}

#[test]
fn test_batch_allows_for_late_readings() {
    // given
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut batch = Batch::default();
    let at_ms = |milliseconds| start + Duration::from_millis(milliseconds);

    // when the reading that sees a change comes a millisecond late, as the
    // scheduler makes them, and the next two come on time
    // then writes have still stopped for two ticks at the second
    assert!(!batch.tick(true, at_ms(1), &timings));
    assert!(!batch.tick(false, at_ms(1000), &timings));
    assert!(batch.tick(false, at_ms(2000), &timings));
}

#[test]
fn test_batch_reports_long_runs_every_max_wait() {
    // given
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut batch = Batch::default();

    // when a change is seen every second from 0 to 65 s, then nothing
    let sent: Vec<u64> = (0..=70)
        .filter(|&seconds| batch.tick(seconds <= 65, at(start, seconds), &timings))
        .collect();

    // then one send per 30 s while writes go on, and one once they stop
    assert_eq!(sent, vec![30, 61, 67]);
}

#[test]
fn test_batch_ignores_unchanged_ticks() {
    // given
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut batch = Batch::default();

    // when nothing changes
    // then nothing is sent
    assert!((0..100).all(|seconds| !batch.tick(false, at(start, seconds), &timings)));
}

#[test]
fn test_batch_clear_drops_pending() {
    // given a change not sent yet
    let start = Instant::now();
    let timings = WatchTimings::default();
    let mut batch = Batch::default();
    assert!(!batch.tick(true, at(start, 0), &timings));

    // when the batch is cleared
    batch.clear();

    // then the change is never sent
    assert!((1..40).all(|seconds| !batch.tick(false, at(start, seconds), &timings)));
}
