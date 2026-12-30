use super::*;

/// Moves a library of these games, all their files in the system's directory as older
/// versions put them, and checks that they are then at `expected`, and stay there.
async fn assert_sorted(games: &[GameRoms<'_>], subfolders: &str, expected: &[(&str, &[u8])]) {
    // given
    let mut env = TestEnv::new().await;
    env.import_games_dat("Sega - Dreamcast", "1", games).await;
    for (game, roms) in games {
        let folder = env.tmp_directory.join(game);
        std::fs::create_dir(&folder).unwrap();
        for (name, data) in *roms {
            std::fs::write(folder.join(name), data).unwrap();
        }
        let path = folder.to_str().unwrap();
        env.run(&["import-roms", "-u", "first", path])
            .await
            .unwrap();
    }
    env.move_out_of_folders().await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    env.set_string("GAME_SUBFOLDERS", subfolders, system.id)
        .await;

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    let after = snapshot(&system_directory);
    let files: BTreeMap<PathBuf, Vec<u8>> = after
        .iter()
        .filter(|(path, ..)| path.is_file())
        .map(|(path, ..)| (path.clone(), std::fs::read(path).unwrap()))
        .collect();
    let expected = expected
        .iter()
        .map(|(path, data)| (system_directory.join(path), data.to_vec()));
    assert_eq!(files, expected.collect());
    let rows = env.rows().await;
    assert_eq!(rows.0.len(), files.len());
    assert!(rows.1.iter().all(|(_, romfile)| romfile.is_some()));

    // when, then
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(snapshot(&system_directory), after);
    assert_eq!(env.rows().await, rows);
}

/// A sheet that is a game of its own, as `create-dats` lists every file, stays beside
/// its tracks.
#[tokio::test]
async fn test_file_per_game() {
    let sheet: (&str, &[u8]) = ("Alpha.gdi", b"a");
    let track: (&str, &[u8]) = ("Alpha (Track 1).bin", b"track");
    assert_sorted(
        &[("Alpha", &[sheet]), ("Alpha (Track 1)", &[track])],
        "never",
        &[sheet, track],
    )
    .await;
}

/// Two sets and a CUE game share a file, which each set gets a copy of.
#[tokio::test]
async fn test_shared_file() {
    assert_sorted(
        &[
            ("Alpha", &[("a.gdi", b"a"), ("track02.raw", b"shared")]),
            ("Beta", &[("b.gdi", b"b"), ("track02.raw", b"shared")]),
            ("Cue", &[("c.cue", b"c"), ("track02.raw", b"shared")]),
        ],
        "never",
        &[
            ("Alpha/a.gdi", b"a"),
            ("Alpha/track02.raw", b"shared"),
            ("Beta/b.gdi", b"b"),
            ("Beta/track02.raw", b"shared"),
            ("c.cue", b"c"),
            ("track02.raw", b"shared"),
        ],
    )
    .await;
}

/// The game has the name of its system, whose directory is not its folder.
#[tokio::test]
async fn test_game_named_as_its_system() {
    assert_sorted(
        &[("Sega - Dreamcast", &[("disc.gdi", b"gdi"), ("1.bin", b"1")])],
        "never",
        &[
            ("Sega - Dreamcast/1.bin", b"1"),
            ("Sega - Dreamcast/disc.gdi", b"gdi"),
        ],
    )
    .await;
}

/// The discs share `IP.BIN`, and the folder that theirs are in.
#[tokio::test]
async fn test_discs() {
    for (subfolders, folder) in [("never", ""), ("multiple", "Game/"), ("always", "Game/")] {
        let path = |disc: u8, name: &str| format!("{folder}Game (Disc {disc})/{name}");
        let paths = [
            path(1, "1.gdi"),
            path(1, "IP.BIN"),
            path(2, "2.gdi"),
            path(2, "IP.BIN"),
        ];
        assert_sorted(
            &[
                ("Game (Disc 1)", &[("1.gdi", b"1"), ("IP.BIN", b"ip")]),
                ("Game (Disc 2)", &[("2.gdi", b"2"), ("IP.BIN", b"ip")]),
            ],
            subfolders,
            &[
                (&paths[0], b"1"),
                (&paths[1], b"ip"),
                (&paths[2], b"2"),
                (&paths[3], b"ip"),
            ],
        )
        .await;
    }
}
