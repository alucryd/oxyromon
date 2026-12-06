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
    let custom_game_directory = env
        .system_directory(&system)
        .await
        .join("Another Test Game (USA, Europe)");

    let dat_path = env.fixture_source("Test System (20220101) (With Supplement Game).dat");

    // when
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();

    // then
    let games = find_games(&mut env.connection).await;
    assert_eq!(games.len(), 4);
    assert!(!games.iter().any(|game| game.custom));
    assert!(
        !games
            .iter()
            .any(|game| game.name == "Another Test Game (USA, Europe)")
    );

    let official_game = games
        .iter()
        .find(|game| game.name == "Another Test Game (USA, Europe) (En,Fr)")
        .unwrap();
    assert!(!official_game.custom);

    let roms = find_roms(&mut env.connection).await;
    let official_rom = roms
        .iter()
        .find(|rom| rom.game_id == official_game.id)
        .unwrap();
    assert!(official_rom.romfile_id.is_some());

    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);
    let romfile = romfiles.first().unwrap();
    assert_eq!(romfile.id, official_rom.romfile_id.unwrap());
    assert!(romfile.path.ends_with(
        "Test System/Another Test Game (USA, Europe) (En,Fr)/Another Test Game (USA, Europe).rom"
    ));
    assert!(env.romfile_path(romfile).is_file());
    assert!(!custom_game_directory.exists());
}
