use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two games alike but for their data tracks, the first imported
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks());
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    std::fs::remove_file(&set.dat_path).unwrap();
    for game in &set.games {
        std::fs::remove_file(&game.zip_path).unwrap();
    }

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    env.run(&[
        "import-roms",
        "-u",
        "skip",
        set.games[0].folder.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(env.romfiles().await.len(), 5);

    // a format to convert imported games to, and a copy of its folder under a name that is no
    // game's, so that only its tracks tell its game
    env.set_string("PREFER_FORMAT", "ZIP", system.id).await;
    let reimport_root = env.tmp_directory.join("reimport");
    let reimport_game_a = reimport_root.join("dump");
    std::fs::create_dir_all(&reimport_game_a).unwrap();
    for name in set.games[0].file_hashes.keys() {
        std::fs::copy(
            system_directory.join("Game A").join(name),
            reimport_game_a.join(name),
        )
        .unwrap();
    }

    // when
    env.run(&["import-roms", "-u", "skip", reimport_root.to_str().unwrap()])
        .await
        .unwrap();

    // then Game B gets nothing, Game A is not converted, and the copy stays in its folder
    assert_eq!(env.romfiles().await.len(), 5);
    assert!(!system_directory.join("Game B").exists());
    let imported_roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(imported_roms.len(), 5);
    let game_a_id = imported_roms[0].game_id;
    assert!(imported_roms.iter().all(|rom| rom.game_id == game_a_id));

    for name in set.games[0].file_hashes.keys() {
        assert!(
            reimport_game_a.join(name).is_file(),
            "file moved out of re-imported folder: {name}"
        );
    }

    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(
            !romfile.path.contains("/Trash/"),
            "trashed romfile after check-roms: {}",
            romfile.path
        );
    }
}
