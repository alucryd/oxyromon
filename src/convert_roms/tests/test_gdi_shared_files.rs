use super::*;

/// A library of "Game A" and "Game B", which list the same GDI set, its files in one
/// `Games.zip`, and its directory.
async fn games_of_the_same_files(extension: &str) -> (TestEnv, PathBuf) {
    let files = gdi_files("", extension, 1);
    let files = files.iter();
    let roms: Vec<(&str, &[u8])> = files.map(|(name, data)| (&**name, &**data)).collect();
    one_archive(&[("Game A", &roms), ("Game B", &roms)], &roms).await
}

/// The CHD of `game`, and the other files of its set in its folder.
fn converted_paths(directory: &Path, game: &str) -> [PathBuf; 3] {
    let folder = directory.join(game);
    [
        folder.join("IP.BIN"),
        folder.join("disc.gdi"),
        directory.join(format!("{game}.chd")),
    ]
}

/// Two games list the same files, all in one archive: each gets its own, in a folder of
/// its name as with `ORIGINAL`, and the archive stays until both have.
#[tokio::test]
async fn test_archive() {
    // given
    let (mut env, directory) = games_of_the_same_files(BIN_EXTENSION).await;
    let archive_path = directory.join("Games.zip");
    let archive = std::fs::read(&archive_path).unwrap();

    // when
    let output = convert_all(&mut env, &["CHD", "--game-exact", "Game A"]).await;

    // then
    assert!(
        output.contains("still holds ROMs that were not converted, keeping it"),
        "{output}"
    );
    assert_eq!(std::fs::read(&archive_path).unwrap(), archive);
    let mut expected = converted_paths(&directory, "Game A").to_vec();
    expected.push(archive_path.clone());
    assert!(contents(&directory).into_keys().eq(expected));
    assert_all_complete(&mut env).await;

    // when
    convert_all(&mut env, &["CHD"]).await;

    // then
    assert!(!archive_path.exists());
    assert!(directory.join("Game B.chd").is_file());
    assert_all_complete(&mut env).await;
}

/// Both of them in one run.
#[tokio::test]
async fn test_archive_in_one_run() {
    // given
    let (mut env, directory) = games_of_the_same_files(ISO_EXTENSION).await;

    // when
    convert_all(&mut env, &["CHD"]).await;

    // then
    let expected = ["Game A", "Game B"].map(|game| converted_paths(&directory, game));
    assert!(
        contents(&directory)
            .into_keys()
            .eq(expected.into_iter().flatten())
    );
    assert_all_complete(&mut env).await;
}

/// A file, or a link to nothing, stands where the folder of "Game A" would go: that game
/// is skipped, and not the other.
#[tokio::test]
async fn test_archive_folder_taken() {
    for is_link in [false, true] {
        // given
        let (mut env, directory) = games_of_the_same_files(BIN_EXTENSION).await;
        let folder = directory.join("Game A");
        if is_link {
            std::os::unix::fs::symlink("nothing", &folder).unwrap();
        } else {
            std::fs::write(&folder, b"stray").unwrap();
        }

        // when
        let output = convert_all(&mut env, &["CHD"]).await;

        // then
        assert!(
            output.contains("Game A\" already exists, skipping"),
            "{output}"
        );
        assert_eq!(folder.is_symlink(), is_link);
        assert!(is_link || std::fs::read(&folder).unwrap() == b"stray");
        assert!(directory.join("Games.zip").is_file());
        for path in converted_paths(&directory, "Game B") {
            assert!(path.is_file(), "{}", path.display());
        }
    }
}

/// The folder made for a game that is then left alone goes, one that was there stays.
#[tokio::test]
async fn test_archive_converted_meanwhile() {
    for has_folder in [false, true] {
        assert_left_alone_meanwhile(has_folder).await;
    }
}

/// Another run converts one of the two games once this one has made its files, and keeps
/// the archive for the other: this one leaves that game alone.
async fn assert_left_alone_meanwhile(has_folder: bool) {
    // given
    let (mut env, directory) = games_of_the_same_files(BIN_EXTENSION).await;
    if has_folder {
        std::fs::create_dir(directory.join("Game A")).unwrap();
    }
    let mut other = other_connection(&mut env).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    term.on_text("Moving to", move || {
        block_on(async move {
            let romfile = find_romfiles(&mut other).await.remove(0);
            let game = find_games(&mut other).await.remove(0);
            for rom in find_roms_by_game_id_no_parents(&mut other, game.id).await {
                assert_eq!(rom.romfile_id, Some(romfile.id));
                update_rom_romfile(&mut other, rom.id, None).await;
            }
        });
    });

    // when
    env.run(&["convert-roms", "-a", "-f", "CHD", "--game-exact", "Game A"])
        .await
        .unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains("Games.zip\" converted meanwhile, skipping"),
        "{output}"
    );
    assert!(
        contents(&directory)
            .into_keys()
            .eq([directory.join("Games.zip")])
    );
    assert_eq!(directory.join("Game A").exists(), has_folder);
}

/// A companion of two sets, both in the system's directory as older versions put them,
/// is loose until both are in an archive.
#[tokio::test]
async fn test_companion() {
    // given
    let mut sets = [("Game A", 1), ("Game B", 2)]
        .map(|(game, seed)| (game, gdi_files(game, BIN_EXTENSION, seed)));
    let companion = synthetic_bytes(512, 3, 3);
    for (_, files) in &mut sets {
        files[1] = ("IP.BIN".to_owned(), companion.clone());
    }
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    env.move_out_of_folders().await;
    convert_all(&mut env, &["CHD"]).await;
    let path = system_directory.join("IP.BIN");

    // when
    convert_all(&mut env, &["ZIP", "--game-exact", "Game A"]).await;

    // then
    assert!(system_directory.join("Game A.zip").is_file());
    assert_eq!(std::fs::read(&path).unwrap(), companion);
    assert_all_complete(&mut env).await;

    // when
    convert_all(&mut env, &["ZIP"]).await;

    // then
    let expected = ["Game A.zip", "Game B.zip"].map(|name| system_directory.join(name));
    assert!(contents(&system_directory).into_keys().eq(expected));
    assert_all_complete(&mut env).await;
}

/// Converts one of two games that list the same tracks from their CHD to `format`, which
/// makes the file `name`, and checks that the CHD stays for the other.
async fn assert_chd_stays(format: &str, name: &str) {
    // given
    let sets = [("Game A", gdi_files("", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    convert_all(&mut env, &["CHD"]).await;
    let system = env.system().await;
    let roms = env.roms_with_romfiles(&system).await;
    let chd_id = roms
        .iter()
        .find(|rom| rom.name == "track01.bin")
        .unwrap()
        .romfile_id;
    let tracks: Vec<(String, Vec<u8>)> = sets[0].1[2..].to_vec();
    let tracks: Vec<(&str, &[u8])> = tracks
        .iter()
        .map(|(name, data)| (&**name, &**data))
        .collect();
    let games: [GameRoms<'_>; 1] = [("Game B", &tracks)];
    env.import_games_dat("Other System", "1", &games).await;
    let games = find_games(&mut env.connection).await;
    let game = games.iter().find(|game| game.name == "Game B").unwrap();
    for rom in find_roms_by_game_id_no_parents(&mut env.connection, game.id).await {
        update_rom_romfile(&mut env.connection, rom.id, chd_id).await;
    }
    let chd_path = system_directory.join("Game A.chd");
    let chd = std::fs::read(&chd_path).unwrap();

    // when
    env.run(&["convert-roms", "-s", &system.name, "-f", format])
        .await
        .unwrap();

    // then
    assert!(system_directory.join(name).is_file());
    assert_eq!(std::fs::read(&chd_path).unwrap(), chd);
    assert_eq!(
        find_roms_by_romfile_id(&mut env.connection, chd_id.unwrap())
            .await
            .len(),
        3
    );
}

#[tokio::test]
async fn test_chd_to_original() {
    assert_chd_stays("ORIGINAL", "Game A/track01.bin").await;
}

#[tokio::test]
async fn test_chd_to_archive() {
    assert_chd_stays("ZIP", "Game A.zip").await;
}
