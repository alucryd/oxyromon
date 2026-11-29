use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a complete game, and one with a track of its two
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let complete = env.fixture("Test Game (USA, Europe).rom").await;
    let track = env
        .fixture("Test Game (USA, Europe) (CUE BIN) (Track 01).bin")
        .await;
    env.import_roms(&[&complete, &track]).await;
    let system = env.system().await;
    let partial = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|game| game.name == "Test Game (USA, Europe) (CUE BIN)")
        .unwrap();
    assert_eq!(partial.completion, 1);

    // when naming only the complete game, then -i leaves it be
    let matches = subcommand()
        .try_get_matches_from([
            "purge-games",
            "-s",
            &system.name,
            "-i",
            "-g",
            "Test Game (USA, Europe)",
        ])
        .unwrap();
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert!(
        games
            .iter()
            .filter(|game| game.id == partial.id || game.name == "Test Game (USA, Europe)")
            .all(|game| game.completion > 0)
    );

    // when
    let matches = subcommand()
        .try_get_matches_from(["purge-games", "-s", &system.name, "-i"])
        .unwrap();
    main(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    // then only the incomplete one is purged, with no game asked for
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let completion = |name: &str| {
        games
            .iter()
            .find(|game| game.name == name)
            .unwrap()
            .completion
    };
    assert_eq!(completion("Test Game (USA, Europe)"), 2);
    assert_eq!(completion("Test Game (USA, Europe) (CUE BIN)"), 0);
}
