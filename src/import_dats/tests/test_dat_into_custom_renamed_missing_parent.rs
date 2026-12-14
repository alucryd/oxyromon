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

    let renamed_path =
        env.fixture_source("Test System Supplement (20200805) (Renamed Missing Parent).dat");

    // when
    let result = env
        .run(&[
            "import-dats",
            "--into",
            "Test System",
            renamed_path.to_str().unwrap(),
        ])
        .await;

    // then
    assert!(result.is_err());
    let games = find_games(&mut env.connection).await;
    let custom_game = games
        .iter()
        .find(|game| game.name == "Another Test Game (USA, Europe)")
        .unwrap();
    assert!(custom_game.custom);

    let roms = find_roms(&mut env.connection).await;
    let custom_rom = roms
        .iter()
        .find(|rom| rom.game_id == custom_game.id)
        .unwrap();
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);
    let romfile = romfiles.first().unwrap();
    assert_eq!(custom_rom.romfile_id, Some(romfile.id));
    assert!(env.romfile_path(romfile).is_file());
}
