use crate::test_support::TestEnv;
use tokio::fs;

#[tokio::test]
async fn test() {
    // given two complete games of one loose ROM each, imported flat, then
    // switched to one subfolder a game: the sort has two moves, Asia's
    // first. A plain file where Japan's subfolder should be blocks the
    // second, so Asia's move lands and commits and Japan's then fails
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;

    for romfile_name in ["Test Game (Asia).rom", "Test Game (Japan).rom"] {
        let romfile_path = env.tmp_directory.join(romfile_name);
        fs::copy(env.fixture_source(romfile_name), &romfile_path)
            .await
            .unwrap();
        env.import_roms(&[&romfile_path]).await;
    }

    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    let system_directory = env.system_directory(&system).await;
    fs::write(system_directory.join("Test Game (Japan)"), "")
        .await
        .unwrap();

    let before = env.romfiles().await;
    assert_eq!(before.len(), 2);

    // when sorting: Asia's move commits the moment it lands, Japan's move
    // then fails to create its subfolder over the blocking file
    let error = env.run(&["sort-roms", "-a", "-y"]).await.unwrap_err();
    assert!(error.to_string().contains("Failed to create"), "{error}");

    // then the committed move stands, in the database and on disk: its row
    // was committed with the rename, and a later failure can no longer roll
    // it back to a path the file no longer sits on (#471)
    let after = env.romfiles().await;
    let asia_before = before
        .iter()
        .find(|romfile| romfile.path.contains("Asia"))
        .unwrap();
    let asia = after
        .iter()
        .find(|romfile| romfile.path.contains("Asia"))
        .unwrap();
    assert_ne!(asia.path, asia_before.path);
    assert!(
        asia.path.starts_with(&env.stored_path(&system_directory))
            && asia.path.contains("Test Game (Asia)"),
        "{}",
        asia.path
    );
    assert!(env.rom_directory.join(&asia.path).is_file());
    assert!(!env.rom_directory.join(&asia_before.path).is_file());

    // and the failed move keeps its row and its file, both still in place
    let japan_before = before
        .iter()
        .find(|romfile| romfile.path.contains("Japan"))
        .unwrap();
    let japan = after
        .iter()
        .find(|romfile| romfile.path.contains("Japan"))
        .unwrap();
    assert_eq!(japan.path, japan_before.path);
    assert!(env.rom_directory.join(&japan.path).is_file());
    assert!(system_directory.join("Test Game (Japan)").is_file());
}
