use super::*;
use crate::config::set_string;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    set_string(&mut env.connection, "GAME_SUBFOLDERS", "always", None).await;
    env.import_dats(&["Test System (20200721).dat"]).await;

    let supplement_path = env.fixture_source("Test System Supplement (20200801).dat");
    env.run(&[
        "import-dats",
        "--into",
        "Test System",
        supplement_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let romfile_path = env.fixture("Another Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    let system = env.system().await;
    let old_game_directory = env
        .system_directory(&system)
        .await
        .join("Another Test Game (USA, Europe)");
    let official_games = find_games(&mut env.connection).await.len() - 1;

    let renamed_path = env.fixture_source("Test System Supplement (20200803) (Renamed).dat");

    // when
    env.run(&[
        "import-dats",
        "--into",
        "Test System",
        renamed_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    let games = find_games(&mut env.connection).await;
    assert_eq!(games.len(), official_games + 1);
    let custom_games: Vec<&Game> = games.iter().filter(|game| game.custom).collect();
    assert_eq!(custom_games.len(), 1);
    let renamed_game = custom_games[0];
    assert_eq!(
        renamed_game.name,
        "Another Test Game - Renamed (USA, Europe)"
    );

    let roms = find_roms(&mut env.connection).await;
    let renamed_rom = roms
        .iter()
        .find(|rom| rom.game_id == renamed_game.id)
        .unwrap();
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);
    let romfile = romfiles.first().unwrap();
    assert_eq!(renamed_rom.romfile_id, Some(romfile.id));
    assert!(env.romfile_path(romfile).is_file());
    assert!(!old_game_directory.exists());
}
