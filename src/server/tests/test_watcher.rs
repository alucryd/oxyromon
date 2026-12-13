use super::*;
use crate::config::set_bool;
use crate::test_support::TestEnv;
use sqlx::sqlite::SqliteConnectOptions;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::sync::broadcast::error::TryRecvError;
use tokio::task::JoinHandle;
use tokio::time::{Duration, sleep, timeout};
use watcher::{WatchTimings, watch_database};

const FAST: WatchTimings = WatchTimings {
    tick: Duration::from_millis(10),
    quiet: Duration::from_millis(50),
    max_wait: Duration::from_secs(1),
};

/// Stops the watcher as the server does, and checks it ends.
async fn stop(cancel: CancellationToken, watcher: JoinHandle<()>) {
    cancel.cancel();
    timeout(Duration::from_secs(5), watcher)
        .await
        .expect("the watcher did not stop")
        .expect("the watcher panicked");
}

#[tokio::test]
async fn test_watcher_reports_another_connections_commit() {
    // given a page listening and the watcher running
    let mut env = TestEnv::new().await;
    let (sse_tx, mut rx) = broadcast::channel::<SseMessage>(100);
    let cancel = CancellationToken::new();
    let watcher = tokio::spawn(watch_database(
        env.pool.connect_options(),
        sse_tx.clone(),
        cancel.clone(),
        FAST,
    ));

    // when another connection commits, again until the watcher has its
    // baseline: the first commit may land before its first reading
    let mut message = None;
    for attempt in 0..50 {
        set_bool(&mut env.connection, "CHD_PARENTS", attempt % 2 == 0, None).await;
        if let Ok(Ok(received)) = timeout(Duration::from_millis(100), rx.recv()).await {
            message = Some(received);
            break;
        }
    }

    // then the page is told
    let message = message.expect("the watcher never reported the commit");
    assert_eq!(message.event, "changed");
    assert_eq!(message.data, "{}");

    stop(cancel, watcher).await;
}

#[tokio::test]
async fn test_watcher_silent_without_pages() {
    // given the watcher running with no page connected
    let mut env = TestEnv::new().await;
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let cancel = CancellationToken::new();
    let watcher = tokio::spawn(watch_database(
        env.pool.connect_options(),
        sse_tx.clone(),
        cancel.clone(),
        FAST,
    ));

    // when another connection commits while nobody listens, and a page
    // connects afterwards
    set_bool(&mut env.connection, "CHD_PARENTS", true, None).await;
    sleep(Duration::from_millis(200)).await;
    let mut rx = sse_tx.subscribe();
    sleep(Duration::from_millis(300)).await;

    // then the page, which loads everything as it connects, is not told
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));

    stop(cancel, watcher).await;
}

#[tokio::test]
async fn test_watcher_opens_nothing_without_pages() {
    // given a database the watcher would create on connecting
    let directory = TempDir::new().unwrap();
    let path = directory.path().join("watched.db");
    let options = SqliteConnectOptions::new()
        .filename(&path)
        .create_if_missing(true);
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let cancel = CancellationToken::new();

    // when the watcher runs with no page connected
    let watcher = tokio::spawn(watch_database(
        Arc::new(options),
        sse_tx.clone(),
        cancel.clone(),
        FAST,
    ));
    sleep(Duration::from_millis(200)).await;

    // then it never connected
    assert!(!path.exists());

    stop(cancel, watcher).await;
}
