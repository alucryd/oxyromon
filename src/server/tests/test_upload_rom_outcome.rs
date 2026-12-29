use super::*;
use crate::test_support::TestEnv;
use axum::extract::FromRequest;

/// Uploads `data` as `filename` and gives the job's result event, with the
/// `job_finished` one that the bell shows.
async fn upload(state: &AppState, filename: &str, data: &[u8]) -> (SseMessage, Value) {
    let mut events = state.sse_tx.events.subscribe();
    let (body, content_type) = multipart(&[("file", Some(filename), data)]);
    let request = axum::http::Request::builder()
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    let form = Multipart::from_request(request, state).await.unwrap();
    let response = upload_rom(State(state.clone()), form).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    tokio::time::timeout(Duration::from_secs(30), async {
        let mut result = None;
        loop {
            let message = events.recv().await.unwrap();
            if message.event == "job_finished" {
                return (
                    result.unwrap(),
                    serde_json::from_str(&message.data).unwrap(),
                );
            }
            result = Some(message);
        }
    })
    .await
    .unwrap()
}

/// An upload is only said to be imported when a ROM was added.
#[tokio::test]
async fn test_upload_rom_outcome() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let rom = std::fs::read(env.fixture_source("Test Game (USA, Europe).rom")).unwrap();
    let state = AppState {
        pool: env.pool.clone(),
        sse_tx: broadcast::channel(16).0.into(),
        cancel: CancellationToken::new(),
    };

    for (name, data, event, status, outcome, message) in [
        (
            "unknown.rom",
            b"unknown".as_slice(),
            "import_rom_complete",
            "skipped",
            "unmatched",
            "No match for unknown.rom. Nothing added.",
        ),
        (
            "renamed.rom",
            &rom,
            "import_rom_complete",
            "completed",
            "added",
            "Imported \"Test Game (USA, Europe)\".",
        ),
        (
            "again.rom",
            &rom,
            "import_rom_complete",
            "skipped",
            "present",
            "again.rom is already in the library. Nothing added.",
        ),
        (
            "empty.rom",
            b"",
            "import_rom_error",
            "failed",
            "failed",
            "empty.rom: the file is empty. Nothing added.",
        ),
    ] {
        // when
        let (result, finished) = upload(&state, name, data).await;

        // then
        assert_eq!(result.event, event, "{name}");
        assert_eq!(finished["status"], status, "{name}");
        assert_eq!(finished["message"], message);
        assert_eq!(finished["import"][outcome], 1, "{name}");
        assert_eq!(finished["import"]["files"][0]["name"], name);
        let games = finished["import"]["games"].as_array().unwrap();
        assert_eq!(games.len(), usize::from(outcome == "added"), "{name}");
        if let [game] = games.as_slice() {
            assert_eq!(game["system_id"], system.id);
        }
    }
    assert_eq!(env.romfiles().await.len(), 1);
}
