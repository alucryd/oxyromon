use super::*;
use crate::test_support::TestEnv;
use std::time::Duration;
use tokio::time::timeout;

/// A web action that panics still reports its failure, so the page clears its
/// spinner and says why.
#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let (sse_tx, mut sse_rx) = broadcast::channel(16);

    spawn_cli_action(
        env.pool.clone(),
        sse_tx,
        "test",
        String::from("started"),
        String::from("done"),
        "failed",
        |_| Box::pin(async { panic!("boom") }),
    );

    assert_eq!(sse_rx.recv().await.unwrap().event, "test_started");
    let message = timeout(Duration::from_secs(5), sse_rx.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.event, "test_error");
    assert!(message.data.contains("failed: panicked: boom"));
}
