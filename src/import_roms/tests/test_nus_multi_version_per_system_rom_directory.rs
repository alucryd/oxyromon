use super::*;
use crate::test_support::{RecordingTerm, TestEnv};
use tempfile::TempDir;

#[tokio::test]
async fn test() {
    // given a title whose entry also lists an older version's TMD and a
    // content only it uses, in a system with a ROM directory of its own
    let mut env = TestEnv::new().await;
    env.import_dats(&["Test System (20261025) (CDN History).dat"])
        .await;
    let system = env.system().await;
    let rom_directory = TempDir::new().unwrap();
    set_directory(
        &mut env.connection,
        "ROM_DIRECTORY",
        &rom_directory.path().to_path_buf(),
        Some(system.id),
    )
    .await;
    env.fixture("Test Game (USA) (Update)").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when its newest version is imported whole
    let import_dir = env.tmp_directory.clone();
    env.run(&["import-roms", import_dir.to_str().unwrap()])
        .await
        .unwrap();

    // then its newest TMD is read from that directory, where import stored
    // it, and nothing warns
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Full as i64);
    // the recording holds what import printed, so a warning would show
    assert!(
        term.contents().contains("Matches \"tmd.48\""),
        "{}",
        term.contents()
    );
    assert!(!term.contents().contains('⚠'), "{}", term.contents());
}
