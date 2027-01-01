use super::*;
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn hashing_leaves_the_pool_available() {
    let env = TestEnv::new().await;
    let path = env.fixture_source("Test Game (USA, Europe).gb");
    let matches = subcommand()
        .try_get_matches_from(["identify".as_ref(), path.as_os_str()])
        .unwrap();
    let (bar, term) = RecordingTerm::progress_bar();
    let pool = env.pool.clone();
    let (send, mut receive) = tokio::sync::oneshot::channel();
    term.on_text("Computing hashes", move || {
        send.send(pool.size() as usize - pool.num_idle()).unwrap();
    });
    report(&env.pool, &matches, &bar).await.unwrap();
    // Only the connection held by TestEnv itself.
    assert_eq!(receive.try_recv().unwrap(), 1);
}
