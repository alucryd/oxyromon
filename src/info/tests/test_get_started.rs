use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

async fn printed(env: &mut TestEnv) -> String {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    get_started(&mut env.connection, &progress_bar)
        .await
        .unwrap();
    term.contents()
}

#[tokio::test]
async fn test_empty_library() {
    let mut env = TestEnv::new().await;

    let output = printed(&mut env).await;

    let directory = env.rom_directory.display().to_string();
    for text in [&directory, "import-dats", "import-roms", "--help"] {
        assert!(output.contains(text), "{text:?} missing from {output}");
    }
}

#[tokio::test]
async fn test_populated_library() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;

    let output = printed(&mut env).await;

    assert!(
        output.contains("1 complete and 0 incomplete games, in 1 files"),
        "{output}"
    );
    assert!(!output.contains("import-dats"), "{output}");
}
