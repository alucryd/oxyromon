use super::*;
use crate::test_support::TestEnv;

/// The web UI's check ends with the files that need a look, and what to do
/// about them. The mutation's text is that of `frontend/src/api.rs`.
#[tokio::test]
async fn test() {
    // given a damaged file
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    env.corrupt(&env.romfile_path(&romfile)).await;
    let (sse_tx, mut events) = broadcast::channel(16);
    let schema = build_schema(
        env.pool.clone(),
        sse_tx,
        StoreIndexLoader::new(env.pool.clone()),
    );

    for (report_only, status) in [(true, "failed"), (false, "moved")] {
        // when it is checked
        let request = async_graphql::Request::new(
            "mutation CheckRoms($systemId: Int, $reportOnly: Boolean!) { \
             checkRoms(systemId: $systemId, reportOnly: $reportOnly) }",
        )
        .variables(async_graphql::Variables::from_json(
            json!({ "systemId": null, "reportOnly": report_only }),
        ));
        let response = schema.execute(request).await;
        assert!(response.errors.is_empty(), "{:?}", response.errors);

        // then the job's result names it
        let data: Value = loop {
            let event = tokio::time::timeout(Duration::from_secs(10), events.recv())
                .await
                .unwrap()
                .unwrap();
            if event.event == "job_finished" {
                break serde_json::from_str(&event.data).unwrap();
            }
        };
        assert_eq!(data["status"], "completed");
        assert_eq!(data["warning"], true);
        let section = &data["report"]["sections"][0];
        assert_eq!(section["status"], status);
        assert_eq!(section["files"][0]["path"], romfile.path.as_str());
        let path = env.single_romfile().await.path;
        assert_eq!(path == romfile.path, report_only);
    }
}
