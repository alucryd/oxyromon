use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: an empty database, as after a purge removed the row a stale page
    // still links to
    let env = TestEnv::new().await;

    // when
    let state = AppState {
        pool: env.pool.clone(),
        sse_tx: broadcast::channel(1).0.into(),
        cancel: CancellationToken::new(),
    };
    let response = download_romfile(Path(1), State(state)).await;

    // then
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
