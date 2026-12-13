use super::*;
use crate::test_support::TestEnv;
use std::time::Duration;
use tokio::time::timeout;

/// Spawns a job through `spawn_cli_action`, waits for `{prefix}_started` and
/// then `{prefix}_error`, and asserts the error message carries `expected`.
async fn panic_job_reports_error(
    prefix: &'static str,
    expected: &str,
    run: impl for<'a> FnOnce(&'a mut SqliteConnection) -> BoxFuture<'a, anyhow::Result<()>>
    + Send
    + 'static,
) {
    let env = TestEnv::new().await;
    let pool = env.pool.clone();
    let (sse_tx, mut sse_rx) = broadcast::channel(16);

    spawn_cli_action(
        pool,
        sse_tx,
        prefix,
        String::from("started"),
        String::from("done"),
        "failed",
        run,
    );

    let started = timeout(Duration::from_secs(5), sse_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(started.event, format!("{prefix}_started"));

    let message = timeout(Duration::from_secs(5), sse_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.event, format!("{prefix}_error"));
    assert!(
        message.data.contains(expected),
        "error event should carry the panic message, got: {message:?}"
    );
}

/// A job that panics still ends the run: the panic is caught and reported as
/// `{prefix}_error` carrying the panic message, rather than killing the task
/// silently and leaving the UI waiting for an event that never arrives.
#[tokio::test]
async fn test() {
    panic_job_reports_error("test", "boom", |_| Box::pin(async move { panic!("boom") })).await;
}

/// A plain `panic!` literal and sqlx's `.expect`, the original panic source of
/// #474, carry a `&str` payload; a formatted `panic!` carries a `String`. The
/// reason extractor downcasts both, so both get their own test.
#[tokio::test]
async fn test_string_payload() {
    panic_job_reports_error("test", "boom 1", |_| {
        Box::pin(async move { panic!("boom {}", 1) })
    })
    .await;
}
