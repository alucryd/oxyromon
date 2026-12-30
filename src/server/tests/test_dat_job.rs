use super::*;
use crate::test_support::TestEnv;
use axum::extract::FromRequest;
use std::io::{Cursor, Write};

async fn upload(update: bool, early_error: bool) -> (Vec<String>, Value) {
    let env = TestEnv::new().await;
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for name in [
        "Test System (20200721).dat",
        "Language Test System (20200721).dat",
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(&std::fs::read(env.fixture_source(name)).unwrap())
            .unwrap();
    }
    let bytes = zip.finish().unwrap().into_inner();
    let (body, content_type) = multipart(&[
        ("file", Some("pair.zip"), &bytes),
        ("update", None, if update { b"true" } else { b"false" }),
    ]);
    let request = axum::http::Request::builder()
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    let (events, mut rx) = broadcast::channel(16);
    let state = AppState {
        pool: env.pool.clone(),
        sse_tx: events.into(),
        cancel: CancellationToken::new(),
    };
    if early_error {
        drop(env.connection);
        state.pool.close().await;
    }
    let form = Multipart::from_request(request, &state).await.unwrap();
    let response = upload_dat(State(state.clone()), form).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    tokio::time::timeout(Duration::from_secs(30), async {
        let mut names = Vec::new();
        let mut id = Value::Null;
        loop {
            let msg = rx.recv().await.unwrap();
            let data: Value = serde_json::from_str(&msg.data).unwrap();
            if msg.event == "job_finished" {
                assert_eq!(data["id"], id);
                assert!(state.sse_tx.active.borrow().is_empty());
                assert!(rx.try_recv().is_err());
                return (names, data);
            }
            if names.is_empty() {
                assert_eq!(msg.event, "import_dat_started");
                id = data["job_id"].clone();
                assert!(id.is_number());
            }
            assert_eq!(data["job_id"], id);
            names.push(msg.event);
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn many_results_one_outcome() {
    let (names, result) = upload(false, false).await;
    assert_eq!(
        names,
        [
            "import_dat_started",
            "import_dat_complete",
            "import_dat_complete"
        ]
    );
    assert_eq!(result["status"], "completed");
    assert_eq!(
        result["message"],
        "pair.zip: 2 imported, 0 skipped, 0 failed"
    );
}

#[tokio::test]
async fn all_skipped() {
    let (names, result) = upload(true, false).await;
    assert_eq!(names, ["import_dat_started"]);
    assert_eq!(result["status"], "skipped");
    assert_eq!(
        result["message"],
        "pair.zip: 0 imported, 2 skipped, 0 failed. Not in the library: turn Update only off to add new systems"
    );
}

#[tokio::test]
async fn failure_before_processing() {
    let (names, result) = upload(false, true).await;
    assert_eq!(names, ["import_dat_started", "import_dat_error"]);
    assert_eq!(result["status"], "failed");
    assert!(
        result["message"]
            .as_str()
            .unwrap()
            .contains("database connection")
    );
}
