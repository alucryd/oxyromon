use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    for romfile_name in ["Test Game (USA, Europe).rom", "Test Game (Japan).rom"] {
        let romfile_path = env.fixture(romfile_name).await;
        env.import_roms(&[&romfile_path]).await;
    }
    let system = env.system().await;

    // when, the second pattern matching both games, the third Japan again
    let matches = crate::check_roms::subcommand().get_matches_from([
        "check-roms",
        "-g",
        "%japan%",
        "-g",
        "test game%",
        "-g",
        "%(japan)",
    ]);
    let games = select_games(&mut env.connection, &matches, system.id)
        .await
        .unwrap();

    // then, each game once
    let names: Vec<&str> = games.iter().map(|game| game.name.as_str()).collect();
    assert_eq!(names, ["Test Game (Japan)", "Test Game (USA, Europe)"]);
}
