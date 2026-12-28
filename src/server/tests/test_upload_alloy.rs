use super::*;
use crate::alloy::tests::{alloy_env, bundle, payload_recipe};
use axum::extract::FromRequest;

#[tokio::test]
async fn test() {
    let (mut env, inputs, output) = alloy_env().await;
    let system = env.system().await;
    let rom = env
        .roms_with_romfiles(&system)
        .await
        .into_iter()
        .find(|r| r.name == "Game (Europe).3ds")
        .unwrap();
    let archive = env.tmp_directory.join("upload.zip");
    bundle(
        &archive,
        &payload_recipe(&inputs, &output),
        "Undub/sound/voice.bin",
    );
    let (body, content_type) = multipart(&[
        ("file", Some("Recipe.zip"), &std::fs::read(archive).unwrap()),
        ("rom", None, rom.id.to_string().as_bytes()),
    ]);
    let request = axum::http::Request::builder()
        .header(header::CONTENT_TYPE, content_type)
        .body(Body::from(body))
        .unwrap();
    let (sse_tx, mut events) = broadcast::channel(10);
    let state = AppState {
        pool: env.pool.clone(),
        sse_tx: sse_tx.into(),
        cancel: CancellationToken::new(),
    };
    let upload = Multipart::from_request(request, &state).await.unwrap();
    assert_eq!(
        upload_patch(State(state), upload).await.status(),
        StatusCode::ACCEPTED
    );
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let message = events.recv().await.unwrap();
            match message.event.as_str() {
                "import_patch_complete" => break,
                "import_patch_error" => panic!("{}", message.data),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    let files = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(files.len(), 2);
    for file in files {
        assert!(env.rom_directory.join(file.path).is_file());
    }
}
