use super::*;

const NAMES: [&str; 5] = [
    "disc.gdi",
    "IP.BIN",
    "track01.bin",
    "track02.raw",
    "track03.bin",
];

/// GDI sets whose files have the same names: a game, one with the name of its system,
/// and the two discs of another.
fn sets() -> [(&'static str, GdiFiles); 4] {
    sets_named(["Game", "Sega - Dreamcast", "Game (Disc 1)", "Game (Disc 2)"])
}

fn sets_named(games: [&'static str; 4]) -> [(&'static str, GdiFiles); 4] {
    let mut seed = 0;
    games.map(|game| {
        seed += 1;
        (game, gdi_files("", BIN_EXTENSION, seed))
    })
}

/// Moves the loose files of a set out of its own `folder`, to where older versions have them.
async fn move_out_of(env: &mut TestEnv, folder: &Path) {
    for name in NAMES {
        let path = folder.join(name);
        let new_path = folder.parent().unwrap().join(name);
        std::fs::rename(&path, &new_path).unwrap();
        let stored_paths = [env.stored_path(&new_path), env.stored_path(&path)];
        sqlx::query("UPDATE romfiles SET path = ? WHERE path = ?")
            .bind(&stored_paths[0])
            .bind(&stored_paths[1])
            .execute(&mut *env.connection)
            .await
            .unwrap();
    }
    std::fs::remove_dir(folder).unwrap();
}

/// Converts the sets of a library from a format to the next and back, and checks that
/// `sort-roms` changes nothing after any of them, folders included, and that the sets are
/// then as they were.
async fn assert_sorted_after_each((mut env, system_directory): (TestEnv, PathBuf)) {
    // given
    let before = contents(&system_directory);
    assert_eq!(before.len(), 20);

    for format in [
        "ORIGINAL", "ZIP", "ORIGINAL", "7Z", "CHD", "ZIP", "CHD", "ORIGINAL",
    ] {
        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(!output.contains("skipping"), "{format}: {output}");
        let after = snapshot(&system_directory);
        for (path, ..) in &after {
            let is_empty = path.is_dir() && dir_entry_names(path).is_empty();
            assert!(!is_empty, "{format}: {} is empty", path.display());
        }
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        assert_eq!(snapshot(&system_directory), after, "{format}");
        assert_all_complete(&mut env).await;
    }
    assert_eq!(contents(&system_directory), before);
}

#[tokio::test]
async fn test_never() {
    assert_sorted_after_each(loose_gdi_sets("never", &sets()).await).await;
}

#[tokio::test]
async fn test_multiple() {
    assert_sorted_after_each(loose_gdi_sets("multiple", &sets()).await).await;
}

#[tokio::test]
async fn test_always() {
    assert_sorted_after_each(loose_gdi_sets("always", &sets()).await).await;
}

/// The folder of a letter has the name of a game, and of the folder that two discs share.
#[tokio::test]
async fn test_letter_folder() {
    for subfolders in ["never", "multiple", "always"] {
        // given
        let sets = sets_named(["G", "Sega - Dreamcast", "G (Disc 1)", "G (Disc 2)"]);
        let (mut env, system_directory) = loose_gdi_sets(subfolders, &sets).await;
        let system = env.system().await;
        env.set_string("REGIONS_ALL_SUBFOLDERS", "alpha", system.id)
            .await;
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        assert!(system_directory.join("G/G").is_dir());

        // when, then
        assert_sorted_after_each((env, system_directory)).await;
    }
}

/// Loose files straight in the folder of a letter, as older versions put them, and those of
/// a disc sorted before `GAME_SUBFOLDERS` changed: the archive stays in the letter's folder.
#[tokio::test]
async fn test_letter_folder_not_sorted() {
    for (subfolders, game, archive_path) in [
        ("never", "G", "G/G.zip"),
        ("multiple", "G (Disc 1)", "G/G/G (Disc 1).zip"),
    ] {
        // given
        let sets = [(game, gdi_files("", BIN_EXTENSION, 1))];
        let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
        let system = env.system().await;
        env.set_string("REGIONS_ALL_SUBFOLDERS", "alpha", system.id)
            .await;
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        if subfolders == "never" {
            move_out_of(&mut env, &system_directory.join("G").join(game)).await;
        }
        env.set_string("GAME_SUBFOLDERS", subfolders, system.id)
            .await;

        // when
        convert_all(&mut env, &["ZIP"]).await;

        // then
        let archive_path = system_directory.join(archive_path);
        assert!(contents(&system_directory).into_keys().eq([archive_path]));
    }
}

/// The archive or CHD of a game whose name has a "/" goes where any game's does too, and
/// its loose files back to their folder.
#[tokio::test]
async fn test_slash_in_name() {
    for (subfolders, name) in [("never", "Sega/Game"), ("always", "Sega/Game/Sega/Game")] {
        for formats in [vec!["ZIP"], vec!["7Z"], vec!["CHD"], vec!["ZIP", "CHD"]] {
            // given
            let sets = [("Sega/Game", gdi_files("", BIN_EXTENSION, 1))];
            let (mut env, system_directory) = loose_gdi_sets(subfolders, &sets).await;
            let before = contents(&system_directory);

            for format in &formats {
                // when
                convert_all(&mut env, &[format]).await;

                // then
                let extension = format.to_lowercase();
                let new_path = system_directory.join(format!("{name}.{extension}"));
                assert!(new_path.is_file(), "{subfolders} {formats:?} {format}");
            }

            // when
            convert_all(&mut env, &["ORIGINAL"]).await;

            // then
            let after = contents(&system_directory);
            assert!(after == before, "{subfolders} {formats:?}");
        }
    }
}

/// A set that is all in the system's directory, as older versions put it, and archives
/// not sorted since `GAME_SUBFOLDERS` changed, convert to where `sort-roms` wants them.
#[tokio::test]
async fn test_not_sorted() {
    for (from, to) in [
        ("never", "always"),
        ("always", "never"),
        ("multiple", "always"),
    ] {
        for format in ["ZIP", "CHD"] {
            // given
            let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
            let (mut env, system_directory) = loose_gdi_sets(from, &sets).await;
            let before = contents(&system_directory);
            env.move_out_of_folders().await;
            let system = env.system().await;

            // when, then
            convert_all(&mut env, &["ZIP"]).await;
            env.set_string("GAME_SUBFOLDERS", to, system.id).await;
            if format == "CHD" {
                convert_all(&mut env, &["CHD"]).await;
            }
            convert_all(&mut env, &["ORIGINAL"]).await;
            assert_eq!(contents(&system_directory), before, "{from} {to} {format}");
        }
    }
}

/// The files of a disc are in the folder it shares with the others, as older versions put
/// them: its archive or its CHD goes there, not in one more folder of that name.
#[tokio::test]
async fn test_disc_in_the_shared_folder() {
    for subfolders in ["multiple", "always"] {
        for (format, extension) in [("ZIP", "zip"), ("7Z", "7z"), ("CHD", "chd")] {
            // given
            let game = "Game (Disc 1)";
            let sets = [(game, gdi_files("", BIN_EXTENSION, 1))];
            let (mut env, system_directory) = loose_gdi_sets(subfolders, &sets).await;
            let shared = system_directory.join("Game");
            move_out_of(&mut env, &shared.join(game)).await;

            // when
            convert_all(&mut env, &[format]).await;

            // then
            assert!(shared.join(format!("{game}.{extension}")).is_file());
            assert!(!shared.join("Game").exists());
        }
    }
}

/// An import converts a set before all its files are there, one alone included.
#[tokio::test]
async fn test_incomplete() {
    for (subfolders, archive_path) in [("never", "Game.zip"), ("always", "Game/Game.zip")] {
        // given
        let files = gdi_files("", BIN_EXTENSION, 1);
        let sets = [("Game", files.clone())];
        let (mut env, system_directory) = loose_gdi_sets(subfolders, &sets).await;
        let folder = system_directory.join("Game");
        let system = env.system().await;
        for rom in env.roms_with_romfiles(&system).await {
            if rom.name != "disc.gdi" {
                delete_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
                std::fs::remove_file(folder.join(&rom.name)).unwrap();
            }
        }

        // when
        convert_incomplete(&mut env, "ZIP").await;

        // then
        let archive_path = system_directory.join(archive_path);
        assert_eq!(
            env.single_romfile().await.path,
            env.stored_path(&archive_path)
        );
        assert!(contents(&system_directory).into_keys().eq([archive_path]));
        assert_eq!(folder.exists(), subfolders == "always");

        // when
        convert_incomplete(&mut env, "ORIGINAL").await;

        // then
        let expected = BTreeMap::from([(folder.join("disc.gdi"), files[0].1.clone())]);
        assert_eq!(contents(&system_directory), expected);
    }
}

/// A file in the folder that the library does not know stays, and the folder with it.
#[tokio::test]
async fn test_other_file_in_the_folder() {
    // given
    let (mut env, system_directory) = loose_gdi_sets("never", &sets()[..1]).await;
    let note_path = system_directory.join("Game/notes.txt");
    std::fs::write(&note_path, b"notes").unwrap();

    // when
    convert_all(&mut env, &["ZIP"]).await;

    // then
    let paths = [note_path, system_directory.join("Game.zip")];
    assert!(contents(&system_directory).into_keys().eq(paths));
}

/// Something in the way of a set's archive: the set stays in it, and no other does.
#[tokio::test]
async fn test_archive_to_original_place_taken() {
    for name in ["Game", "Game/track03.bin"] {
        // given
        let (mut env, system_directory) = loose_gdi_sets("never", &sets()).await;
        convert_all(&mut env, &["ZIP"]).await;
        let path = system_directory.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"stray").unwrap();

        // when
        let output = convert_all(&mut env, &["ORIGINAL"]).await;

        // then
        let warning = format!("{name}\" already exists, skipping");
        assert!(output.contains(&warning), "{output}");
        assert_eq!(std::fs::read(&path).unwrap(), b"stray");
        assert!(system_directory.join("Game.zip").is_file());
        for (game, _) in &sets()[1..] {
            let names = dir_entry_names(&system_directory.join(game));
            assert_eq!(names, NAMES.map(str::to_owned).into());
        }
    }
}

/// A file with the name of the folder that a set's archive or CHD needs: the set stays
/// loose, and the next one is converted.
#[tokio::test]
async fn test_loose_to_archive_or_chd_folder_taken() {
    for format in ["ZIP", "7Z", "CHD"] {
        // given
        let (mut env, system_directory) = loose_gdi_sets("always", &sets()[..2]).await;
        let path = system_directory.join("Game");
        move_out_of(&mut env, &path).await;
        std::fs::write(&path, b"stray").unwrap();
        let before = contents(&system_directory);

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(
            output.contains("Game\" already exists, skipping"),
            "{output}"
        );
        let after = contents(&system_directory);
        for path in NAMES.map(|name| system_directory.join(name)).iter() {
            assert_eq!(after.get(path), before.get(path), "{format}");
        }
        assert_eq!(after[&path], b"stray");
        let next = sets()[1].0;
        let next_path = format!("{next}/{next}.{}", format.to_lowercase());
        assert!(system_directory.join(next_path).is_file(), "{format}");
    }
}

/// The folders made for the archive of a set that is not sorted go when the check fails.
#[tokio::test]
async fn test_to_archive_failed_check() {
    for (format, game) in [("ZIP", "Game"), ("7Z", "Game"), ("ZIP", "Sega/Game")] {
        // given
        let sets = [(game, gdi_files("", BIN_EXTENSION, 1))];
        let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
        env.move_out_of_folders().await;
        let _ = std::fs::remove_dir(system_directory.join("Sega"));
        let system = env.system().await;
        env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
        std::fs::write(system_directory.join("track03.bin"), b"damaged").unwrap();
        let before = snapshot(&system_directory);

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(output.contains("Integrity check failed"), "{output}");
        assert_eq!(snapshot(&system_directory), before);
    }
}

/// The folders made for a set that fails its check go.
#[tokio::test]
async fn test_archive_to_original_failed_check() {
    // given
    let (mut env, system_directory) = loose_gdi_sets("multiple", &sets()[2..3]).await;
    convert_all(&mut env, &["ZIP"]).await;
    let zip_path = system_directory.join("Game (Disc 1).zip");
    std::fs::rename(system_directory.join("Game/Game (Disc 1).zip"), &zip_path).unwrap();
    std::fs::remove_dir(system_directory.join("Game")).unwrap();
    let stored_path = env.stored_path(&zip_path);
    sqlx::query("UPDATE romfiles SET path = ?")
        .bind(stored_path)
        .execute(&mut *env.connection)
        .await
        .unwrap();
    sqlx::query("UPDATE roms SET crc = '00000000', md5 = '', sha1 = '' WHERE name = 'track03.bin'")
        .execute(&mut *env.connection)
        .await
        .unwrap();

    // when
    let output = convert_all(&mut env, &["ORIGINAL"]).await;

    // then
    assert!(output.contains("Integrity check failed"), "{output}");
    assert_eq!(
        dir_entry_names(&system_directory),
        ["Game (Disc 1).zip".to_owned()].into()
    );
}
