use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a DSi title whose entry lists two versions, each with a TMD laid
    // out as the Wii's, zipped without the newest version's content, which
    // import extracts as a partial archive
    let mut env = TestEnv::new().await;
    env.import_dats(&["Test System (20261129) (CDN DSi).dat"])
        .await;
    let system = env.system().await;
    let archive = env
        .fixture("Test Game (USA) (DSiWare) (Missing Content).zip")
        .await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["import-roms", archive.to_str().unwrap()])
        .await
        .unwrap();

    // then the missing content leaves it partial, and nothing warns
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Partial as i64);
    // the recording holds what import printed, so a warning would show
    assert!(
        term.contents().contains("Matches \"tmd.512\""),
        "{}",
        term.contents()
    );
    assert!(!term.contents().contains('⚠'), "{}", term.contents());
}
