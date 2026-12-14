use super::*;
use crate::config::set_string;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    set_string(&mut env.connection, "GAME_SUBFOLDERS", "always", None).await;
    env.import_dats(&["Test System (20200721).dat"]).await;

    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    let official_game = find_games(&mut env.connection)
        .await
        .into_iter()
        .find(|game| game.name == "Test Game (USA, Europe)")
        .unwrap();
    let official_rom = find_roms(&mut env.connection)
        .await
        .into_iter()
        .find(|rom| rom.game_id == official_game.id)
        .unwrap();
    let romfile_id = official_rom.romfile_id.unwrap();

    let supplement_path =
        env.fixture_source("Test System Supplement (20200804) (Official Renamed).dat");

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
    let survivor = games
        .iter()
        .find(|game| game.id == official_game.id)
        .unwrap();
    assert_eq!(survivor.name, "Test Game (USA, Europe)");
    assert!(!survivor.custom);

    let roms = find_roms(&mut env.connection).await;
    let rom = roms.iter().find(|rom| rom.id == official_rom.id).unwrap();
    assert_eq!(rom.game_id, official_game.id);
    assert_eq!(rom.romfile_id, Some(romfile_id));

    let romfile = find_romfiles(&mut env.connection)
        .await
        .into_iter()
        .find(|romfile| romfile.id == romfile_id)
        .unwrap();
    assert!(env.romfile_path(&romfile).is_file());
}
