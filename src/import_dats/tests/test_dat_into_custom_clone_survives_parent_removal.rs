use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    env.import_dats(&["Test System (20200721).dat"]).await;

    // a custom clone of an official game
    let supplement_path = env.fixture_source("Test System Supplement (20200801) (Clone).dat");
    env.run(&[
        "import-dats",
        "--into",
        "Test System",
        supplement_path.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let games = find_games(&mut env.connection).await;
    let parent = games
        .iter()
        .find(|game| game.name == "Test Game (Japan)")
        .unwrap();
    let custom_game = games
        .iter()
        .find(|game| game.name == "Another Test Game (USA, Europe)")
        .unwrap();
    assert_eq!(custom_game.parent_id, Some(parent.id));

    // the update renames its parent away
    let dat_path = env.fixture_source("Test System (20210401).dat");

    // when
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    // then
    let games = find_games(&mut env.connection).await;
    assert!(!games.iter().any(|game| game.name == "Test Game (Japan)"));
    let custom_game = games
        .iter()
        .find(|game| game.name == "Another Test Game (USA, Europe)")
        .unwrap();
    assert!(custom_game.custom);
    assert_eq!(custom_game.parent_id, None);
    let roms = find_roms(&mut env.connection).await;
    assert!(roms.iter().any(|rom| rom.game_id == custom_game.id));
}
