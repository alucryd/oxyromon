use super::*;

/// `import-roms` converts the game of the file it imports to `PREFER_FORMAT`.
#[tokio::test]
async fn test() {
    // given a game with its first track in Trash and another one missing
    let (mut env, system_directory) = loose_games(&[(
        "Game",
        &[
            ("Game (Track 1).bin", b"the first track"),
            ("Game (Track 2).bin", b"the second track"),
            ("Game.cue", b"the cue sheet"),
        ],
    )])
    .await;
    trash_good_file(&mut env, &system_directory.join("Game (Track 1).bin")).await;
    std::fs::remove_file(system_directory.join("Game (Track 2).bin")).unwrap();
    env.run(&["purge-roms", "-m", "-y"]).await.unwrap();
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "ZIP", system.id).await;

    // when
    let import_path = env.tmp_directory.join("Game (Track 2).bin");
    std::fs::write(&import_path, b"the second track").unwrap();
    env.import_roms(&[&import_path]).await;

    // then
    assert!(dir_entry_names(&system_directory.join("Trash")).is_empty());
    let archive_path = system_directory.join("Game.zip");
    assert_archive_outlives_purge(&mut env, &archive_path, 3).await;
}
