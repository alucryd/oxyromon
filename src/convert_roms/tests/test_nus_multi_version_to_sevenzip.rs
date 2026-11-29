use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a title whose entry also lists an older version's TMD and a
    // content only it uses, its newest version imported whole
    let mut env = TestEnv::new().await;
    env.import_dats(&["Test System (20261025) (CDN History).dat"])
        .await;
    env.fixture("Test Game (USA) (Update)").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let import_dir = env.tmp_directory.clone();
    env.run(&["import-roms", import_dir.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // when converted to 7z, and its completion computed again
    env.run(&["convert-roms", "-f", "7Z", "-a"]).await.unwrap();
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();

    // then it is still complete, its newest TMD read from the archive, and
    // nothing warns
    let romfiles = env.romfiles().await;
    assert!(romfiles.iter().all(|romfile| romfile.path.ends_with(".7z")));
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
