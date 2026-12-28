use super::*;
use crate::test_support::TestEnv;
use axum::body::to_bytes;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY outside the global one, and a ROM
    // imported into it
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let expected = tokio::fs::read(env.fixture_source("Test Game (USA, Europe).rom"))
        .await
        .unwrap();
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    assert!(system_rom_directory.join(&romfile.path).is_file());
    assert!(!env.rom_directory.join(&romfile.path).exists());

    // when
    let state = AppState {
        pool: env.pool.clone(),
        sse_tx: broadcast::channel(1).0.into(),
        cancel: CancellationToken::new(),
    };
    let response = download_romfile(Path(romfile.id), State(state)).await;

    // then
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(body.as_ref(), expected.as_slice());
}
