use super::*;
use crate::test_support::TestEnv;
use std::time::Duration;
use tokio::time::timeout;

/// A job that panics still ends the run: the panic is caught and reported as
/// `{prefix}_error` carrying the panic message, rather than killing the task
/// silently and leaving the UI waiting for an event that never arrives.
#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let pool = env.pool.clone();
    let (sse_tx, mut sse_rx) = broadcast::channel(16);

    spawn_cli_action(
        pool,
        sse_tx,
        "test",
        String::from("started"),
        String::from("done"),
        "failed",
        |_| Box::pin(async move { panic!("boom") }),
    );

    let started = timeout(Duration::from_secs(5), sse_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(started.event, "test_started");

    let message = timeout(Duration::from_secs(5), sse_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.event, "test_error");
    assert!(
        message.data.contains("boom"),
        "error event should carry the panic message, got: {message:?}"
    );
}
