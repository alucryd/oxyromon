use super::*;
use crate::test_support::{TestEnv, dir_entry_names, rom_hashes};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks());
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();

    // and only their two folders staged, under names that are no game's, so that only
    // their tracks tell their games
    let staging = env.tmp_directory.join("staging");
    std::fs::remove_file(&set.dat_path).unwrap();
    for game in &set.games {
        std::fs::remove_file(&game.zip_path).unwrap();
    }
    let dump_a = staging.join("dump-a");
    let dump_b = staging.join("dump-b");
    std::fs::rename(&set.games[0].folder, &dump_a).unwrap();
    std::fs::rename(&set.games[1].folder, &dump_b).unwrap();

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    // when
    env.run(&["import-roms", "-u", "skip", staging.to_str().unwrap()])
        .await
        .unwrap();

    // then both games are complete in the database
    let full_games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(full_games.len(), 2);
    for game in &full_games {
        assert_eq!(game.completion, 2, "game \"{}\" not complete", game.name);
    }

    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 10);

    for (game_name, fixture, source_dir) in [
        ("Game A", &set.games[0], &dump_a),
        ("Game B", &set.games[1], &dump_b),
    ] {
        let game_dir = system_directory.join(game_name);
        assert_eq!(
            dir_entry_names(&game_dir),
            fixture.file_hashes.keys().cloned().collect()
        );

        for (file_name, &(expected_size, ref expected_sha1)) in &fixture.file_hashes {
            let file_path = game_dir.join(file_name);
            let bytes = std::fs::read(&file_path).unwrap();
            let (actual_size, _, _, actual_sha1) = rom_hashes(&bytes);
            assert_eq!(actual_size as u64, expected_size, "{game_name}/{file_name}");
            assert_eq!(actual_sha1, *expected_sha1, "{game_name}/{file_name}");
            let stored = env.stored_path(&file_path);
            assert!(
                romfiles.iter().any(|rf| rf.path == stored),
                "missing DB romfile for {stored}"
            );
        }

        assert!(
            !source_dir.exists(),
            "source folder not removed: {}",
            source_dir.display()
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
