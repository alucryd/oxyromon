use super::*;

/// The ZIPs of two GDI sets naming their files alike are extracted, as each holds a file
/// the DAT does not list: each set is then whole, where `sort-roms` wants it.
#[tokio::test]
async fn test() {
    // given
    let sets = [50, 60].map(|seed| {
        let mut set = gdi_only_set(seed);
        // a sheet that both games list would match neither for sure
        set[0].1.extend(format!("{seed}\n").bytes());
        set
    });
    let games = ["Game (Disc 1)", "Game (Disc 2)"];
    for (subfolders, folder) in [("never", ""), ("multiple", "Game")] {
        let roms = sets.each_ref().map(|set| as_roms(set));
        let mut env = library_with_files(&[(games[0], &roms[0]), (games[1], &roms[1])], &[]).await;
        let system = env.system().await;
        env.set_string("GAME_SUBFOLDERS", subfolders, system.id)
            .await;
        let path = env.tmp_directory.join("dump.zip");

        // when
        for roms in &roms {
            let entries = [roms, &[("readme.txt", b"readme".as_slice())][..]].concat();
            crate::test_support::write_zip(&path, &entries, zip::CompressionMethod::Stored);
            import_with_output(&mut env, &["-u", "skip"], &path).await;
        }

        // then
        let directory = env.system_directory(&system).await.join(folder);
        assert_eq!(romfiles_on_disk(&mut env).await, 8);
        for (game, set) in games.iter().zip(&sets) {
            for (name, data) in set {
                let path = directory.join(game).join(name);
                assert!(std::fs::read(path).unwrap() == *data);
            }
        }
        let rows = env.rows().await;
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        assert_eq!(env.rows().await, rows);
    }
}

/// A system's custom extension names a game's only file, not each file of a set, which an
/// update of its DAT can list.
#[tokio::test]
async fn test_custom_extension() {
    // given
    let mut env = crate::test_support::TestEnv::new().await;
    let dat = env.fixture_source("Test System (20000000).dat");
    env.run(&["import-dats", "-e", "img", dat.to_str().unwrap()])
        .await
        .unwrap();
    let set = gdi_only_set(50);
    let roms = as_roms(&set);
    env.import_games_dat("Test System", "20300101", &[("Game", &roms)])
        .await;
    let system = env.system().await;
    assert_eq!(system.custom_extension.as_deref(), Some("img"));
    let path = env.tmp_directory.join("dump.zip");
    let entries = [&roms, &[("readme.txt", b"readme".as_slice())][..]].concat();
    crate::test_support::write_zip(&path, &entries, zip::CompressionMethod::Stored);

    // when
    import_with_output(&mut env, &["-u", "skip"], &path).await;

    // then
    assert_eq!(romfiles_on_disk(&mut env).await, set.len());
    let directory = env.system_directory(&system).await.join("Game");
    for (name, data) in &set {
        assert!(std::fs::read(directory.join(name)).unwrap() == *data);
    }
    let rows = env.rows().await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(env.rows().await, rows);
}
