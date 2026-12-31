use super::*;

/// Converts a set to `format` while another connection keeps the write lock for
/// longer than a write waits. Checks that this fails and leaves the library as it
/// was, and that the next run converts the set.
async fn assert_converted_once_unlocked(env: &mut TestEnv, directory: &Path, format: &str) {
    // given
    sqlx::query("PRAGMA busy_timeout = 0")
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let files = contents(directory);
    let rows = env.rows().await;
    let mut other = other_connection(env).await;
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut other)
        .await
        .unwrap();
    let args = ["convert-roms", "-f", format, "-a"];

    // when
    let error = env.run(&args).await.unwrap_err();

    // then
    assert!(format!("{error:#}").contains("locked"), "{error:#}");
    assert_eq!(contents(directory), files);
    assert_eq!(env.rows().await, rows);

    // when
    sqlx::query("ROLLBACK").execute(&mut other).await.unwrap();
    env.run(&args).await.unwrap();

    // then
    assert_all_complete(env).await;
}

#[tokio::test]
async fn test_locked() {
    let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    let before = contents(&system_directory);

    assert_converted_once_unlocked(&mut env, &system_directory, "CHD").await;
    assert!(system_directory.join("Game.chd").is_file());
    assert!(!system_directory.join("Game/track01.bin").exists());

    assert_converted_once_unlocked(&mut env, &system_directory, "ORIGINAL").await;
    assert_eq!(contents(&system_directory), before);
}

#[tokio::test]
async fn test_locked_from_archive() {
    for format in ["ZIP", "7Z"] {
        let sets = [("Game", gdi_files("", ISO_EXTENSION, 1))];
        let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
        let before = contents(&system_directory);
        convert_all(&mut env, &[format]).await;

        assert_converted_once_unlocked(&mut env, &system_directory, "CHD").await;
        assert!(system_directory.join("Game.chd").is_file());

        convert_all(&mut env, &["ORIGINAL"]).await;
        assert_eq!(contents(&system_directory), before);
    }
}

#[tokio::test]
async fn test_locked_to_archive() {
    for format in ["ZIP", "7Z"] {
        let sets = [("Game", gdi_files("", ISO_EXTENSION, 1))];
        let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
        let before = contents(&system_directory);
        convert_all(&mut env, &["CHD"]).await;

        assert_converted_once_unlocked(&mut env, &system_directory, format).await;
        assert!(!system_directory.join("Game.chd").exists());

        convert_all(&mut env, &["ORIGINAL"]).await;
        assert_eq!(contents(&system_directory), before);
    }
}

/// Another run, a `sort-roms` that has begun to file games by letter, moves `name`
/// once this one has made the files of `format`, `from` another, and before it stores
/// them: the new files go, as the set would be split or lose a file, and the set
/// converts once the other run is done.
async fn assert_moved_meanwhile(from: &str, format: &str, name: &str, warning: &str) {
    // given
    let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    if from != "ORIGINAL" {
        convert_all(&mut env, &[from]).await;
    }
    let system = env.system().await;
    env.set_string("REGIONS_ALL_SUBFOLDERS", "alpha", system.id)
        .await;
    let path = system_directory.join(name);
    let moved_path = system_directory.join("G").join(name);
    let stored_paths = [&moved_path, &path].map(|path| env.stored_path(path));
    let mut expected = contents(&system_directory);
    let data = expected.remove(&path).unwrap();
    expected.insert(moved_path.clone(), data);
    let romfiles = env.romfiles().await.len();
    let mut other = other_connection(&mut env).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    term.on_text("Moving to", move || {
        std::fs::create_dir_all(moved_path.parent().unwrap()).unwrap();
        std::fs::rename(path, moved_path).unwrap();
        block_on(async move {
            let [moved_path, path] = stored_paths;
            sqlx::query("UPDATE romfiles SET path = ? WHERE path = ?")
                .bind(moved_path)
                .bind(path)
                .execute(&mut other)
                .await
                .unwrap();
        })
    });

    // when
    env.run(&["convert-roms", "-a", "-f", format])
        .await
        .unwrap();

    // then
    let output = term.contents();
    assert!(output.contains(warning), "{output}");
    assert_eq!(contents(&system_directory), expected);
    assert_eq!(env.romfiles().await.len(), romfiles);

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    convert_all(&mut env, &[format]).await;

    // then
    assert_all_complete(&mut env).await;
    let converted = contents(&system_directory);
    let names: Vec<&str> = match format {
        "CHD" => vec!["Game/IP.BIN", "Game/disc.gdi", "Game.chd"],
        "ZIP" => vec!["Game.zip"],
        _ => vec![
            "Game/IP.BIN",
            "Game/disc.gdi",
            "Game/track01.bin",
            "Game/track02.raw",
            "Game/track03.bin",
        ],
    };
    let paths = names
        .iter()
        .map(|name| system_directory.join("G").join(name));
    assert!(converted.into_keys().eq(paths));
}

#[tokio::test]
async fn test_track_moved_meanwhile() {
    let warning = "GDI track converted or moved meanwhile, skipping";
    assert_moved_meanwhile("ORIGINAL", "CHD", "Game/track03.bin", warning).await;
}

#[tokio::test]
async fn test_sheet_moved_meanwhile_to_chd() {
    let warning = "GDI sheet converted or moved meanwhile, skipping";
    assert_moved_meanwhile("ORIGINAL", "CHD", "Game/disc.gdi", warning).await;
}

#[tokio::test]
async fn test_sheet_moved_meanwhile_to_original() {
    let warning = "GDI sheet converted or moved meanwhile, skipping";
    assert_moved_meanwhile("CHD", "ORIGINAL", "Game/disc.gdi", warning).await;
}

#[tokio::test]
async fn test_archive_moved_meanwhile() {
    let warning = "Archive converted or moved meanwhile, skipping";
    assert_moved_meanwhile("ZIP", "CHD", "Game.zip", warning).await;
}

#[tokio::test]
async fn test_moved_meanwhile_to_archive() {
    let warning = "GDI sheet converted or moved meanwhile, skipping";
    assert_moved_meanwhile("CHD", "ZIP", "Game/disc.gdi", warning).await;
    let warning = "GDI set's file converted or moved meanwhile, skipping";
    assert_moved_meanwhile("CHD", "ZIP", "Game/IP.BIN", warning).await;
}

/// Another run has moved the archive, but not stored its new path yet.
#[tokio::test]
async fn test_archive_moved_before_its_row() {
    // given
    let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    convert_all(&mut env, &["ZIP"]).await;
    let rows = env.rows().await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let path = system_directory.join("Game.zip");
    let moved_path = system_directory.join("Moved.zip");
    let paths = (path.clone(), moved_path.clone());
    term.on_text("Moving to", move || {
        std::fs::rename(paths.0, paths.1).unwrap()
    });

    // when
    env.run(&["convert-roms", "-a", "-f", "CHD"]).await.unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains("Game.zip\" is no longer there, skipping"),
        "{output}"
    );
    assert!(
        contents(&system_directory)
            .into_keys()
            .eq([moved_path.clone()])
    );
    assert_eq!(env.rows().await, rows);

    // when
    std::fs::rename(moved_path, path).unwrap();
    convert_all(&mut env, &["CHD"]).await;

    // then
    assert!(system_directory.join("Game.chd").is_file());
    assert_all_complete(&mut env).await;
}

/// Converts a set to `format` while its rows can be written but not committed.
/// Checks that this fails and leaves the library as it was, and that the next run
/// converts the set.
async fn assert_not_committed(env: &mut TestEnv, directory: &Path, format: &str) {
    // given
    for statement in [
        "CREATE TABLE refusals (id INTEGER REFERENCES romfiles (id) DEFERRABLE INITIALLY DEFERRED)",
        "CREATE TRIGGER refuse AFTER INSERT ON romfiles BEGIN INSERT INTO refusals VALUES (-1); END",
    ] {
        sqlx::query(statement)
            .execute(&mut *env.connection)
            .await
            .unwrap();
    }
    let files = contents(directory);
    let rows = env.rows().await;
    let args = ["convert-roms", "-f", format, "-a"];

    // when
    let error = env.run(&args).await.unwrap_err();

    // then
    assert!(
        format!("{error:#}").contains("Failed to commit transaction"),
        "{error:#}"
    );
    assert_eq!(contents(directory), files);
    assert_eq!(env.rows().await, rows);

    // when
    for statement in ["DROP TRIGGER refuse", "DROP TABLE refusals"] {
        sqlx::query(statement)
            .execute(&mut *env.connection)
            .await
            .unwrap();
    }
    env.run(&args).await.unwrap();

    // then
    assert_all_complete(env).await;
}

#[tokio::test]
async fn test_not_committed() {
    let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    let before = contents(&system_directory);

    assert_not_committed(&mut env, &system_directory, "CHD").await;
    assert!(system_directory.join("Game.chd").is_file());

    assert_not_committed(&mut env, &system_directory, "ORIGINAL").await;
    assert_eq!(contents(&system_directory), before);
}

#[tokio::test]
async fn test_not_committed_from_archive() {
    for format in ["ZIP", "7Z"] {
        let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
        let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
        let before = contents(&system_directory);
        convert_all(&mut env, &[format]).await;

        assert_not_committed(&mut env, &system_directory, "CHD").await;
        assert!(system_directory.join("Game.chd").is_file());

        convert_all(&mut env, &["ORIGINAL"]).await;
        assert_eq!(contents(&system_directory), before);
    }
}

#[tokio::test]
async fn test_not_committed_to_archive() {
    for format in ["ZIP", "7Z"] {
        let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
        let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
        let before = contents(&system_directory);
        convert_all(&mut env, &["CHD"]).await;

        assert_not_committed(&mut env, &system_directory, format).await;
        assert!(!system_directory.join("Game.chd").exists());

        convert_all(&mut env, &["ORIGINAL"]).await;
        assert_eq!(contents(&system_directory), before);
    }
}

/// The second of the tracks cannot be put in its place: the first one does not stay
/// in its own.
#[tokio::test]
async fn test_track_not_placed() {
    // given
    let files = gdi_files("", BIN_EXTENSION, 1);
    let track = files.iter().find(|(name, _)| name == "track02.raw");
    let track = track.unwrap().1.clone();
    let (mut env, system_directory) = loose_gdi_sets("never", &[("Game", files)]).await;
    convert_all(&mut env, &["CHD"]).await;
    let before = contents(&system_directory);
    let rows = env.rows().await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let directory = system_directory.clone();
    term.on_text("track03.bin\"", move || {
        let files = contents(&directory);
        let (staged_path, _) = files.iter().find(|(_, data)| **data == track).unwrap();
        std::fs::remove_file(staged_path).unwrap();
    });

    // when
    let error = env.run(&["convert-roms", "-a", "-f", "ORIGINAL"]).await;

    // then
    let error = format!("{:#}", error.unwrap_err());
    assert!(error.contains("track02.raw"), "{error}");
    assert_eq!(contents(&system_directory), before);
    assert_eq!(env.rows().await, rows);
}

/// Nor can the sheet out of an archive: the CHD does not stay.
#[tokio::test]
async fn test_sheet_not_placed() {
    // given
    let files = gdi_files("", BIN_EXTENSION, 1);
    let sheet = files[0].1.clone();
    let (mut env, system_directory) = loose_gdi_sets("never", &[("Game", files)]).await;
    convert_all(&mut env, &["ZIP"]).await;
    let before = contents(&system_directory);
    let rows = env.rows().await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let directory = system_directory.clone();
    let place = system_directory.join("Game/IP.BIN");
    let last = format!("Moving to \"{}\"", place.display());
    term.on_text(&last, move || {
        let files = contents(&directory);
        let (staged_path, _) = files.iter().find(|(_, data)| **data == sheet).unwrap();
        std::fs::remove_file(staged_path).unwrap();
    });

    // when
    let error = env.run(&["convert-roms", "-a", "-f", "CHD"]).await;

    // then
    let error = format!("{:#}", error.unwrap_err());
    assert!(error.contains("disc.gdi"), "{error}");
    assert_eq!(contents(&system_directory), before);
    assert_eq!(env.rows().await, rows);
}
