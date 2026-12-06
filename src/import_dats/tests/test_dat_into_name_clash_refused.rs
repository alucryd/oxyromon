use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;

    let games = find_games(&mut env.connection).await;
    let japan_game = games
        .iter()
        .find(|game| game.name == "Test Game (Japan)")
        .unwrap();
    let japan_game_id = japan_game.id;

    let roms = find_roms(&mut env.connection).await;
    let japan_rom = roms
        .iter()
        .find(|rom| rom.game_id == japan_game_id)
        .unwrap();
    assert_eq!(japan_rom.crc.as_deref(), Some("310212e8"));

    let supplement_path = env.fixture_source("Test System Supplement (20200802) (Name Clash).dat");

    // when
    env.run(&[
        "import-dats",
        "--into",
        "Test System",
        supplement_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    let games = find_games(&mut env.connection).await;
    assert_eq!(games.len(), 6);
    assert!(!games.iter().any(|game| game.custom));

    let roms = find_roms(&mut env.connection).await;
    let japan_rom = roms
        .iter()
        .find(|rom| rom.game_id == japan_game_id)
        .unwrap();
    assert_eq!(japan_rom.crc.as_deref(), Some("310212e8"));
}
