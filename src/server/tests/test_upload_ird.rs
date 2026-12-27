use super::*;
use crate::test_support::TestEnv;
use tokio::select;
use tokio::time::{Duration, sleep};

#[tokio::test]
async fn test_upload_ird_reports_a_failed_import() {
    // given
    let env = TestEnv::with_dat("Test System (20200721).dat").await;
    let matches = subcommand().get_matches_from(["server", "--port", "8047"]);
    let pool = env.pool.clone();
    let server = async move {
        main(pool, &matches).await.unwrap();
    };

    let client = async move {
        sleep(Duration::from_millis(100)).await;
        let client = reqwest::Client::new();
        let ird = ("file", Some("x.ird"), b"not an ird".as_slice());

        // an ID that is no number is no ID, and an unknown one is refused up front
        for system in [b"one".as_slice(), b"999999"] {
            let (body, ct) = multipart(&[ird, ("system", None, system)]);
            assert_eq!(post(&client, 8047, "/irds", body, ct).await, 400);
        }

        // when
        let mut events = client
            .get("http://127.0.0.1:8047/events")
            .send()
            .await
            .unwrap();
        // the invalid ID sent last does not replace the valid one
        let (body, ct) = multipart(&[ird, ("system", None, b" 1 "), ("system", None, b"one")]);
        assert_eq!(post(&client, 8047, "/irds", body, ct).await, 202);

        // then
        let mut seen = String::new();
        tokio::time::timeout(Duration::from_secs(30), async {
            while !seen.contains("Failed to import IRD") {
                let chunk = events.chunk().await.unwrap().expect("events ended");
                seen.push_str(&String::from_utf8_lossy(&chunk));
            }
        })
        .await
        .expect("the failed import was never reported");
        assert!(seen.contains("event: import_irds_started"), "{seen}");
        assert!(seen.contains("event: import_irds_error"), "{seen}");
    };

    select! {
        _ = server => {}
        _ = client => {}
    }
}
