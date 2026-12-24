use super::*;
use std::time::Duration;

/// A library of two games of one ROM, each in a ZIP, and its directory.
async fn zipped_games() -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        ("Game A", &[("a.rom", b"rom a")]),
        ("Game B", &[("b.rom", b"rom b")]),
    ];
    env.import_games_dat("Test System", "1", &games).await;
    for (_, roms) in games {
        let (name, data) = roms[0];
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, data).unwrap();
        env.import_roms(&[&path]).await;
    }
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    assert!(system_directory.join("Game A.zip").is_file());
    assert!(system_directory.join("Game B.zip").is_file());
    (env, system_directory)
}

/// Converts the games to `ORIGINAL` while another run, whose writes `other` has
/// yet to commit, changes the first one: once its ROM is extracted,
/// `change_files` does what that run does to the files. Checks that the first
/// game is skipped with `message`, and the second one converted.
async fn assert_left_alone(
    env: &mut TestEnv,
    system_directory: &Path,
    other: SqliteConnection,
    message: &str,
    change_files: impl FnOnce() + Send + 'static,
) {
    let extracted_path = system_directory.join("a.rom");
    commit_once_extracted(extracted_path, other, change_files);
    assert_only_second_converted(env, system_directory, message).await;
}

/// Whether the ROM at `path` is extracted, not only its place held by an empty file.
fn is_extracted(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|metadata| metadata.len() > 0)
}

/// Waits for `extracted_path` in the background, calls `change_files`, then
/// commits the writes of `other`.
fn commit_once_extracted(
    extracted_path: PathBuf,
    mut other: SqliteConnection,
    change_files: impl FnOnce() + Send + 'static,
) {
    tokio::spawn(async move {
        while !is_extracted(&extracted_path) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        change_files();
        sqlx::query("COMMIT").execute(&mut other).await.unwrap();
    });
}

async fn assert_only_second_converted(env: &mut TestEnv, system_directory: &Path, message: &str) {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    let output = term.contents();
    assert!(output.contains(message), "{output}");
    assert!(system_directory.join("b.rom").is_file());
    for extension in [ZIP_EXTENSION, SEVENZIP_EXTENSION] {
        let path = system_directory.join(format!("Game B.{extension}"));
        assert!(!path.exists(), "{}", path.display());
    }
}

/// The path of the file of the ROM `name`, as stored.
async fn stored_path_of(env: &mut TestEnv, name: &str) -> String {
    sqlx::query_scalar(
        "SELECT romfiles.path FROM romfiles JOIN roms ON roms.romfile_id = romfiles.id WHERE roms.name = ?",
    )
    .bind(name)
    .fetch_one(&mut *env.connection)
    .await
    .unwrap()
}

/// Another connection to the database of `env`, holding the write lock.
async fn locking_connection(env: &mut TestEnv) -> SqliteConnection {
    let mut other = other_connection(env).await;
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut other)
        .await
        .unwrap();
    other
}

const CHANGED: &str = "File converted or moved meanwhile, skipping";

#[tokio::test]
async fn test_moved() {
    // given
    let (mut env, system_directory) = zipped_games().await;
    let zip_path = system_directory.join("Game A.zip");
    let moved_path = system_directory.join("1G1R").join("Game A.zip");
    std::fs::create_dir(moved_path.parent().unwrap()).unwrap();
    let mut other = locking_connection(&mut env).await;
    sqlx::query("UPDATE romfiles SET path = ? WHERE path = ?")
        .bind(env.stored_path(&moved_path))
        .bind(env.stored_path(&zip_path))
        .execute(&mut other)
        .await
        .unwrap();

    // when
    let target = moved_path.clone();
    assert_left_alone(&mut env, &system_directory, other, CHANGED, move || {
        std::fs::rename(zip_path, target).unwrap()
    })
    .await;

    // then
    assert!(moved_path.is_file());
    assert!(!system_directory.join("a.rom").exists());
    assert_eq!(
        stored_path_of(&mut env, "a.rom").await,
        env.stored_path(&moved_path)
    );
}

/// `import-roms` puts another game's file in the place of the extracted one, which
/// has the same bytes: the conversion fails, and the file stays.
#[tokio::test]
async fn test_extracted_file_imported() {
    // given
    let games: [GameRoms; 2] = [
        ("Game A", &[("a.rom", b"rom a"), ("x.rom", b"rom x")]),
        ("Game B", &[("x.rom", b"rom x")]),
    ];
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "1", &games[..1]).await;
    let zip_path = env.tmp_directory.join("Game A.zip");
    write_zip(&zip_path, games[0].1, zip::CompressionMethod::Stored);
    env.import_roms(&[&zip_path]).await;
    env.import_games_dat("Test System", "2", &games).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let rom_path = system_directory.join("x.rom");
    let mut other = locking_connection(&mut env).await;
    let romfile_id = create_romfile(
        &mut other,
        &env.stored_path(&rom_path),
        5,
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();
    sqlx::query(
        "UPDATE roms SET romfile_id = ? WHERE game_id = (SELECT id FROM games WHERE name = 'Game B')",
    )
    .bind(romfile_id)
    .execute(&mut other)
    .await
    .unwrap();
    commit_once_extracted(rom_path.clone(), other, || ());

    // when
    let error = env
        .run(&["convert-roms", "-f", "ORIGINAL", "-a", "-g", "Game A"])
        .await
        .unwrap_err();

    // then
    assert!(format!("{error:#}").contains("UNIQUE"), "{error:#}");
    assert!(!system_directory.join("a.rom").exists());
    assert_eq!(std::fs::read(&rom_path).unwrap(), b"rom x");
    let kept = [
        ("Game A", "a.rom", &b"rom a"[..]),
        ("Game A", "x.rom", b"rom x"),
        ("Game B", "x.rom", b"rom x"),
    ];
    assert_roms_kept(&mut env, &kept).await;
}

/// `sort-roms` moves a file before it stores its new path: the row is still the
/// same when the extracted files are stored.
#[tokio::test]
async fn test_moved_but_not_stored() {
    // given
    let (mut env, system_directory) = zipped_games().await;
    let zip_path = system_directory.join("Game A.zip");
    let moved_path = env.tmp_directory.join("moved.zip");
    let other = locking_connection(&mut env).await;

    // when
    let (from, to) = (zip_path.clone(), moved_path.clone());
    let message = "Game A.zip\" is no longer there, skipping";
    assert_left_alone(&mut env, &system_directory, other, message, move || {
        std::fs::rename(from, to).unwrap()
    })
    .await;

    // then
    assert!(moved_path.is_file());
    assert!(!system_directory.join("a.rom").exists());
    assert_eq!(
        stored_path_of(&mut env, "a.rom").await,
        env.stored_path(&zip_path)
    );
}

/// `sort-roms` moves a file before it stores its new path.
#[tokio::test]
async fn test_moved_before_its_turn() {
    for format in ["ZIP", "7Z"] {
        // given
        let (mut env, system_directory) = zipped_games().await;
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();
        let name = format!("Game A.{}", format.to_lowercase());
        let archive_path = system_directory.join(&name);
        std::fs::rename(&archive_path, env.tmp_directory.join(&name)).unwrap();

        // when
        let message = format!("{name}\" is no longer there, skipping");
        assert_only_second_converted(&mut env, &system_directory, &message).await;

        // then
        assert_eq!(
            stored_path_of(&mut env, "a.rom").await,
            env.stored_path(&archive_path)
        );
    }
}

/// `sort-roms` moves the archive once its row is deleted, before the file is.
#[tokio::test]
async fn test_moved_before_its_deletion() {
    // given
    let (mut env, system_directory) = zipped_games().await;
    let zip_path = system_directory.join("Game A.zip");
    let moved_path = env.tmp_directory.join("moved.zip");
    let (from, to) = (zip_path.clone(), moved_path.clone());
    env.connection
        .lock_handle()
        .await
        .unwrap()
        .set_update_hook(move |update| {
            let deleted = matches!(update.operation, sqlx::sqlite::SqliteOperation::Delete);
            if deleted && update.table == "romfiles" && from.exists() {
                std::fs::rename(&from, &to).unwrap();
            }
        });

    // when
    let message = "Game A.zip\" is no longer there, skipping";
    assert_only_second_converted(&mut env, &system_directory, message).await;

    // then
    assert!(moved_path.is_file());
    let rom_path = system_directory.join("a.rom");
    assert_eq!(std::fs::read(&rom_path).unwrap(), b"rom a");
    assert_eq!(
        stored_path_of(&mut env, "a.rom").await,
        env.stored_path(&rom_path)
    );
}

/// The second file is damaged in the archive: neither one stays in the way of the
/// next run.
#[tokio::test]
async fn test_failed_extraction() {
    // given
    let roms: [(&str, &[u8]); 2] = [("a.rom", b"rom a"), ("b.rom", b"rom b")];
    let (mut env, directory) = one_archive(&[("Game", &roms)], &roms).await;
    let zip_path = directory.join("Games.zip");
    let intact = std::fs::read(&zip_path).unwrap();
    let mut damaged = intact.clone();
    let position = damaged.windows(5).position(|data| data == b"rom b");
    damaged[position.unwrap()] = b'R';
    std::fs::write(&zip_path, damaged).unwrap();
    let rows = env.rows().await;
    let args = ["convert-roms", "-f", "ORIGINAL", "-a"];

    // when
    let error = env.run(&args).await.unwrap_err();

    // then
    assert!(format!("{error:#}").contains("checksum"), "{error:#}");
    assert_eq!(env.rows().await, rows);
    for (name, _) in roms {
        assert!(!directory.join(name).exists(), "{name}");
    }

    // when
    std::fs::write(&zip_path, intact).unwrap();
    env.run(&args).await.unwrap();

    // then
    assert!(!zip_path.exists());
    assert_roms_kept(&mut env, &roms.map(|(name, data)| ("Game", name, data))).await;
}

/// The place of the second file is a symlink through a folder that the first one
/// creates: it looks free until then, and is taken, also when it leads nowhere.
#[cfg(unix)]
#[tokio::test]
async fn test_place_taken_meanwhile() {
    let roms: [(&str, &[u8]); 2] = [("a/a.rom", b"rom a"), ("b.rom", b"rom b")];
    for other in [Some(b"other"), None] {
        // given
        let (mut env, directory) = one_archive(&[("Game", &roms)], &roms).await;
        let other_path = directory.join("other");
        if let Some(data) = other {
            std::fs::write(&other_path, data).unwrap();
        }
        let link_path = directory.join("b.rom");
        std::os::unix::fs::symlink("a/../other", &link_path).unwrap();
        let rows = env.rows().await;
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when
        env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
            .await
            .unwrap();

        // then
        let output = term.contents();
        assert!(
            output.contains("b.rom\" already exists, skipping"),
            "{output}"
        );
        assert_eq!(
            std::fs::read(&other_path).ok(),
            other.map(|data| data.to_vec())
        );
        assert!(link_path.is_symlink());
        assert!(!directory.join("a").join("a.rom").exists());
        assert!(directory.join("Games.zip").is_file());
        assert_eq!(env.rows().await, rows);
    }
}

/// Two runs start at the same moment: neither can store a file before both have
/// extracted one, each of another game.
#[tokio::test]
async fn test_two_runs() {
    let games: [GameRoms; 2] = [
        ("Game A", &[("a.rom", b"rom a")]),
        ("Game B", &[("b.rom", b"rom b")]),
    ];
    let entries = games.map(|(_, roms)| roms[0]);
    for shared in [false, true] {
        // given
        let (mut env, directory) = match shared {
            true => one_archive(&games, &entries).await,
            false => zipped_games().await,
        };
        let paths = games.map(|(game, roms)| match shared {
            true => directory.join(game).join(roms[0].0),
            false => directory.join(roms[0].0),
        });
        let mut locking = locking_connection(&mut env).await;
        let mut other = other_connection(&mut env).await;
        let extracted_paths = paths.clone();
        tokio::spawn(async move {
            while !extracted_paths.iter().all(|path| is_extracted(path)) {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
            sqlx::query("COMMIT").execute(&mut locking).await.unwrap();
        });
        let matches = subcommand().get_matches_from(["convert-roms", "-f", "ORIGINAL", "-a"]);

        // when
        let (first, second) = tokio::join!(
            main(&mut env.connection, &matches, &env.progress_bar),
            main(&mut other, &matches, &env.progress_bar),
        );

        // then
        first.unwrap();
        second.unwrap();
        for ((_, data), path) in entries.iter().zip(&paths) {
            assert_eq!(std::fs::read(path).unwrap(), *data, "{}", path.display());
        }
        assert_eq!(env.romfiles().await.len(), 2);
        assert_roms_kept(
            &mut env,
            &[("Game A", "a.rom", b"rom a"), ("Game B", "b.rom", b"rom b")],
        )
        .await;
        for name in ["Game A.zip", "Game B.zip", "Games.zip"] {
            assert!(!directory.join(name).exists(), "{name}");
        }
    }
}

#[tokio::test]
async fn test_moved_between_two_roms() {
    // given an archive whose first ROM takes a while to extract
    let mut env = TestEnv::new().await;
    let long = vec![0u8; 64 << 20];
    let games: [GameRoms; 2] = [
        ("Game A", &[("a.rom", &long), ("a2.rom", b"rom a2")]),
        ("Game B", &[("b.rom", b"rom b")]),
    ];
    env.import_games_dat("Test System", "1", &games).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    for (name, roms) in games {
        let path = env.tmp_directory.join(format!("{name}.zip"));
        write_zip(&path, roms, zip::CompressionMethod::Stored);
        env.import_roms(&[&path]).await;
    }
    let zip_path = system_directory.join("Game A.zip");
    assert!(zip_path.is_file());
    let moved_path = env.tmp_directory.join("moved.zip");
    let extracted_path = system_directory.join("a.rom");
    let (from, to) = (zip_path.clone(), moved_path.clone());
    let mover = std::thread::spawn(move || {
        while !is_extracted(&extracted_path) {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::fs::rename(from, to).unwrap();
    });

    // when
    let message = "Game A.zip\" is no longer there, skipping";
    assert_only_second_converted(&mut env, &system_directory, message).await;

    // then
    mover.join().unwrap();
    assert!(moved_path.is_file());
    assert!(!system_directory.join("a.rom").exists());
    assert_eq!(
        stored_path_of(&mut env, "a.rom").await,
        env.stored_path(&zip_path)
    );
}

/// An archive that can't be looked at is not one that another run took.
#[cfg(unix)]
#[tokio::test]
async fn test_unreadable_archive() {
    // given an archive replaced by a link to itself
    let (mut env, system_directory) = zipped_games().await;
    let zip_path = system_directory.join("Game A.zip");
    std::fs::remove_file(&zip_path).unwrap();
    std::os::unix::fs::symlink(&zip_path, &zip_path).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    let error = env
        .run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap_err();

    // then
    assert!(format!("{error:#}").contains("Game A.zip"), "{error:#}");
    let output = term.contents();
    assert!(!output.contains("no longer there"), "{output}");
}

/// Another run converts one of three games that share an archive, and keeps it, its
/// row unchanged, for the other two.
#[tokio::test]
async fn test_shared_archive() {
    // given
    let games: [GameRoms; 3] = [
        ("Game A", &[("a.rom", b"rom a")]),
        ("Game B", &[("b.rom", b"rom b")]),
        ("Game C", &[("c.rom", b"rom c")]),
    ];
    let (mut env, directory) = one_archive(&games, &games.map(|(_, roms)| roms[0])).await;
    let system = env.system().await;
    let path = directory.join("a.rom");
    let mut other = locking_connection(&mut env).await;
    let romfile_id = create_romfile(
        &mut other,
        &env.stored_path(&path),
        5,
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();
    sqlx::query("UPDATE roms SET romfile_id = ? WHERE name = 'a.rom'")
        .bind(romfile_id)
        .execute(&mut other)
        .await
        .unwrap();
    let extracted_path = directory.join("Game A").join("a.rom");
    let stored_path = path.clone();
    commit_once_extracted(extracted_path.clone(), other, move || {
        std::fs::write(stored_path, b"rom a").unwrap();
    });
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains("\"Game A\" converted meanwhile, skipping"),
        "{output}"
    );
    assert!(!extracted_path.exists());
    assert_eq!(
        stored_path_of(&mut env, "a.rom").await,
        env.stored_path(&path)
    );
    assert!(!directory.join("Games.zip").exists());
    assert_roms_kept(
        &mut env,
        &[
            ("Game A", "a.rom", b"rom a"),
            ("Game B", "b.rom", b"rom b"),
            ("Game C", "c.rom", b"rom c"),
        ],
    )
    .await;
}
