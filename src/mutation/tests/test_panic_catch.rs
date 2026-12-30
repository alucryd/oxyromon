use super::*;
use crate::test_support::TestEnv;
use std::time::Duration;
use tokio::time::timeout;

/// Spawns a job through `spawn_cli_action`, waits for `{prefix}_started` and
/// then `{prefix}_error`, and asserts the error message carries `expected`.
async fn panic_job_reports_error(
    prefix: &'static str,
    expected: &str,
    run: impl for<'a> FnOnce(
        &'a mut SqliteConnection,
    ) -> BoxFuture<'a, anyhow::Result<Option<serde_json::Value>>>
    + Send
    + 'static,
) {
    let env = TestEnv::new().await;
    let pool = env.pool.clone();
    let (sse_tx, mut sse_rx) = broadcast::channel(16);

    spawn_cli_action(
        pool,
        sse_tx.into(),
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

/// The literal above, like sqlx's `.expect("literal")`, carries a `&'static
/// str`; the `String` arm needs an owned payload, which `panic_any` is the
/// only reliable way to produce. A formatted `panic!` does not: rustc folds
/// `panic!("boom {}", 1)` into a static `&str` payload at every opt-level,
/// verified by probing the caught payload's downcasts, so the test would
/// pass vacuously through the `&str` arm.
#[tokio::test]
async fn test_string_payload() {
    panic_job_reports_error("test", "boom 1", |_| {
        Box::pin(async move { std::panic::panic_any(String::from("boom 1")) })
    })
    .await;
}
