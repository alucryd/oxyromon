//! Tells the open pages when the database changed, whoever changed it: this
//! server, the CLI, or `oxyromon mcp` over stdio.

use super::{SseMessage, sse_send};
use crate::database::get_data_version;
use log::LevelFilter;
use serde_json::json;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection};
use sqlx::{ConnectOptions, Connection};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::select;
use tokio::sync::broadcast;
use tokio::time::MissedTickBehavior;
use tokio_util::sync::CancellationToken;

/// How often the watcher reads the database, and how it batches the changes it
/// sees into `changed` events.
#[derive(Clone, Copy, Debug)]
pub struct WatchTimings {
    /// Time between two readings.
    pub tick: Duration,
    /// How long writes must stop before their changes are sent.
    pub quiet: Duration,
    /// How long a change may wait while writes go on, so that a long job,
    /// committing every second, still shows its progress.
    pub max_wait: Duration,
}

impl Default for WatchTimings {
    fn default() -> Self {
        Self {
            tick: Duration::from_secs(1),
            quiet: Duration::from_secs(2),
            max_wait: Duration::from_secs(30),
        }
    }
}

/// The changes seen and not yet sent.
#[derive(Debug, Default)]
pub(super) struct Batch {
    /// When the oldest change not yet sent was seen.
    first: Option<Instant>,
    /// When the latest change was seen.
    last: Option<Instant>,
}

impl Batch {
    /// Records one reading, `changed` when the database changed since the
    /// previous one, and says whether to send `changed` now: once writes have
    /// stopped for `quiet`, or once the oldest change has waited `max_wait`.
    ///
    /// Readings come a tick apart give or take the scheduler's delay, so half a
    /// tick of slack keeps one that comes a hair early from counting as a tick
    /// short, which would hold the page back a whole tick more.
    pub(super) fn tick(&mut self, changed: bool, now: Instant, timings: &WatchTimings) -> bool {
        if changed {
            self.first.get_or_insert(now);
            self.last = Some(now);
        }
        let (Some(first), Some(last)) = (self.first, self.last) else {
            return false;
        };
        let slack = timings.tick / 2;
        if now - last + slack >= timings.quiet || now - first + slack >= timings.max_wait {
            self.clear();
            return true;
        }
        false
    }

    /// Forgets the changes not yet sent.
    pub(super) fn clear(&mut self) {
        self.first = None;
        self.last = None;
    }
}

/// How many readings in a row may fail before the watcher gives up on its
/// connection and opens another.
const FAILURES_BEFORE_REOPENING: u32 = 3;

/// The readings taken so far, and what they call for.
#[derive(Debug, Default)]
pub(super) struct Readings {
    /// The last value read. `data_version` is a counter of the connection's
    /// own, so there is none after the connection changes.
    baseline: Option<i64>,
    /// How many readings in a row have failed.
    failures: u32,
    /// Whether the connection was given up on since the last reading, in which
    /// case the next one counts as a change: the failures may have hidden one.
    reopened: bool,
    /// Whether the last attempt to connect failed.
    connect_failing: bool,
    batch: Batch,
}

impl Readings {
    /// Records a reading of `version` and says whether to send `changed` now.
    /// The first reading after a page connects is only a baseline, since the
    /// page loads everything as it connects.
    pub(super) fn succeeded(&mut self, version: i64, now: Instant, timings: &WatchTimings) -> bool {
        let changed = self
            .baseline
            .map_or(self.reopened, |baseline| baseline != version);
        self.baseline = Some(version);
        self.failures = 0;
        self.reopened = false;
        self.batch.tick(changed, now, timings)
    }

    /// Records a failed reading and says whether to give up on the connection
    /// and open another, once a few have failed in a row: a connection whose
    /// worker has gone fails for good, where a new one may not. Until then, the
    /// baseline stays, so what a failure hid shows once a reading succeeds.
    pub(super) fn failed(&mut self) -> bool {
        self.failures += 1;
        if self.failures < FAILURES_BEFORE_REOPENING {
            return false;
        }
        self.baseline = None;
        self.failures = 0;
        self.reopened = true;
        true
    }

    /// Records a failed attempt to connect and says whether to warn: only the
    /// first of a streak does, so a database that stays out of reach while a
    /// page is open does not take a line of the log every tick.
    pub(super) fn connect_failed(&mut self) -> bool {
        !std::mem::replace(&mut self.connect_failing, true)
    }

    /// Records a connection opened, which ends a streak of failures.
    pub(super) fn connected(&mut self) {
        self.connect_failing = false;
    }

    /// Forgets everything: no page is left to tell, and the next one loads
    /// everything as it connects.
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Sends `changed` to the open pages once the database has changed, whoever
/// changed it, until `cancel` is cancelled.
///
/// SQLite tells no other process of a commit, so this polls: once a tick, and
/// only while a page is connected, it reads `PRAGMA data_version`, which is
/// cheap. It reads it on a connection of its own, outside the pool: the value
/// moves only for what other connections do, their commits and their resets of
/// the write-ahead log, and a pool connection may be the one writing. A CLI
/// command resets the log as it exits, so even one that changes nothing makes
/// the open pages refresh once.
pub async fn watch_database(
    options: Arc<SqliteConnectOptions>,
    sse_tx: broadcast::Sender<SseMessage>,
    cancel: CancellationToken,
    timings: WatchTimings,
) {
    // sqlx logs each statement at debug, which would put a line in a debug log
    // every tick: only trace shows the watcher's.
    let options = options.as_ref().clone().log_statements(LevelFilter::Trace);
    let mut interval = tokio::time::interval(timings.tick);
    interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut connection: Option<SqliteConnection> = None;
    let mut readings = Readings::default();

    loop {
        select! {
            _ = cancel.cancelled() => break,
            _ = interval.tick() => {}
        }

        // Nobody to tell, so no reading.
        if sse_tx.receiver_count() == 0 {
            readings.reset();
            continue;
        }

        if connection.is_none() {
            match options.connect().await {
                Ok(opened) => {
                    readings.connected();
                    connection = Some(opened);
                }
                Err(e) => {
                    if readings.connect_failed() {
                        log::warn!("database watcher: failed to connect: {:#}", e);
                    } else {
                        log::debug!("database watcher: failed to connect: {:#}", e);
                    }
                    continue;
                }
            }
        }
        let Some(open) = connection.as_mut() else {
            continue;
        };

        match get_data_version(open).await {
            Ok(version) => {
                if readings.succeeded(version, Instant::now(), &timings) {
                    sse_send(&sse_tx, "changed", json!({}));
                }
            }
            Err(e) => {
                log::debug!("database watcher: failed to read data_version: {:#}", e);
                if readings.failed() {
                    log::warn!("database watcher: reading keeps failing, reconnecting");
                    if let Some(broken) = connection.take() {
                        let _ = broken.close().await;
                    }
                }
            }
        }
    }

    if let Some(connection) = connection {
        let _ = connection.close().await;
    }
}
