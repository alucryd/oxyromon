use super::*;
use crate::test_support::TestEnv;
use axum::response::IntoResponse;
use futures::StreamExt;

// Exercise the actual first SSE frame on every connection, including when
// the previous browser was disconnected throughout a transition.
async fn snapshot(state: &AppState) -> Value {
    let mut body = sse_handler(State(state.clone()))
        .await
        .into_response()
        .into_body()
        .into_data_stream();
    let chunk = tokio::time::timeout(Duration::from_secs(5), body.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let frame = std::str::from_utf8(&chunk).unwrap();
    assert!(frame.starts_with("event: active_jobs"));
    serde_json::from_str(
        frame
            .lines()
            .find_map(|line| line.strip_prefix("data: "))
            .unwrap(),
    )
    .unwrap()
}

#[tokio::test]
async fn reconnect_and_same_kind_jobs() {
    let env = TestEnv::new().await;
    let (events, mut rx) = broadcast::channel(16);
    let state = AppState {
        pool: env.pool.clone(),
        sse_tx: events.into(),
        cancel: CancellationToken::new(),
    };
    let one = state.sse_tx.queue("check_roms", "Checking A".into());
    let two = state.sse_tx.queue("check_roms", "Checking B".into());
    let queued = snapshot(&state).await;
    assert_eq!(queued.as_array().unwrap().len(), 2);
    assert_ne!(queued[0]["id"], queued[1]["id"]);
    assert_eq!(queued[0]["running"], false);
    assert_eq!(queued[1]["running"], false);
    one.running();
    let running = snapshot(&state).await;
    assert_eq!(running[0]["id"], queued[0]["id"]);
    assert_eq!(running[0]["running"], true);
    assert_eq!(running[1], queued[1]);
    one.finish("check_roms_complete", json!({"message":"Checked A"}));
    assert_eq!(snapshot(&state).await, json!([queued[1]]));
    drop(two);
    assert_eq!(snapshot(&state).await, json!([]));
    assert_eq!(rx.try_recv().unwrap().event, "check_roms_complete");
    for (index, status) in ["completed", "failed"].into_iter().enumerate() {
        let message = rx.try_recv().unwrap();
        assert_eq!(message.event, "job_finished");
        let data: Value = serde_json::from_str(&message.data).unwrap();
        assert_eq!(data["id"], queued[index]["id"]);
        assert_eq!(data["status"], status);
    }
    assert!(rx.try_recv().is_err());
}
