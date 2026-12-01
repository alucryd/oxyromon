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

    // when, with a LIKE pattern, its case ignored
    env.run(&["purge-games", "-s", &system.name, "-g", "test game (jap%"])
        .await
        .unwrap();

    // then
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let completion = |name: &str| {
        games
            .iter()
            .find(|game| game.name == name)
            .unwrap()
            .completion
    };
    assert_eq!(completion("Test Game (Japan)"), 0);
    assert_eq!(completion("Test Game (USA, Europe)"), 2);
}
