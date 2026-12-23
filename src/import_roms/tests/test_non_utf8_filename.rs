use super::*;
use crate::test_support::TestEnv;

/// The DAT entry was matched, one romfile is stored under it at the name
/// `stored_name`, and the file is on disk there. A plain ROM imports under
/// its own DAT name, a zip under the DAT's zip name.
async fn assert_imported(env: &mut TestEnv, system: &System, stored_name: &str) {
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);
    let games = find_games_by_ids(
        &mut env.connection,
        roms.iter()
            .map(|rom| rom.game_id)
            .collect::<Vec<i64>>()
            .as_slice(),
    )
    .await;
    assert_eq!(games.len(), 1);

    let game = games.first().unwrap();
    assert_eq!(game.name, "Test Game (USA, Europe)");
    assert_eq!(game.system_id, system.id);

    let rom = roms.first().unwrap();
    assert_eq!(rom.name, "Test Game (USA, Europe).rom");
    assert_eq!(rom.game_id, game.id);

    let romfile = romfiles.first().unwrap();
    let system_directory = env.system_directory(system).await;
    assert_eq!(
        romfile.path,
        system_directory
            .join(stored_name)
            .strip_prefix(&env.rom_directory)
            .unwrap()
            .as_os_str()
            .to_str()
            .unwrap(),
    );
    assert!(env.rom_directory.join(&romfile.path).is_file());
    assert_eq!(rom.romfile_id, Some(romfile.id));
}

/// A scanned file whose name is not valid UTF-8 must not abort the import.
/// Linux file names are arbitrary bytes, and `to_str().unwrap()` panics on
/// them.
#[cfg(unix)]
#[tokio::test]
async fn test() {
    use std::os::unix::ffi::OsStrExt;

    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let bytes = tokio::fs::read(env.fixture_source("Test Game (USA, Europe).rom"))
        .await
        .unwrap();
    let incoming = env.tmp_directory.join("incoming");
    tokio::fs::create_dir(&incoming).await.unwrap();
    // 0xFF 0xFE cannot occur in UTF-8.
    let bad_name = std::ffi::OsStr::from_bytes(b"\xff\xfe.rom");
    let bad_path = incoming.join(bad_name);
    tokio::fs::write(&bad_path, &bytes).await.unwrap();

    let system = env.system().await;

    // when
    env.run(&["import-roms", incoming.to_str().unwrap()])
        .await
        .unwrap();

    // then: the file matched by hash and was moved to the DAT's name
    assert_imported(&mut env, &system, "Test Game (USA, Europe).rom").await;
    assert!(!bad_path.exists());

    // formatting the original name, and explaining a path that is not under
    // the ROM directory, must not panic either
    let original = CommonRomfile::from_path(&bad_path).unwrap();
    let shown = original.to_string();
    assert!(
        shown.contains('\u{FFFD}'),
        "expected a lossy name, got {shown}"
    );
    let error = original
        .get_relative_path(&mut env.connection)
        .await
        .expect_err("a file outside the ROM directory has no stored path");
    let message = format!("{error:#}");
    assert!(
        message.contains('\u{FFFD}'),
        "expected the lossy path in the error, got {message}"
    );
}

/// A zip whose own name is not valid UTF-8 takes the same import path.
#[cfg(unix)]
#[tokio::test]
async fn test_zip() {
    use std::os::unix::ffi::OsStrExt;

    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let bytes = tokio::fs::read(env.fixture_source("Test Game (USA, Europe).rom.zip"))
        .await
        .unwrap();
    let incoming = env.tmp_directory.join("incoming-zip");
    tokio::fs::create_dir(&incoming).await.unwrap();
    // 0xFF 0xFE cannot occur in UTF-8. The extension stays ASCII so the
    // file is still recognised as a zip.
    let bad_name = std::ffi::OsStr::from_bytes(b"\xff\xfe.zip");
    let bad_path = incoming.join(bad_name);
    tokio::fs::write(&bad_path, &bytes).await.unwrap();

    let system = env.system().await;

    // when
    env.run(&["import-roms", incoming.to_str().unwrap()])
        .await
        .unwrap();

    // then: matched by hash and stored under the DAT's zip name
    assert_imported(&mut env, &system, "Test Game (USA, Europe).zip").await;
    assert!(!bad_path.exists());
}

/// A path that has to be stored as text is skipped, not stored under a lossy
/// name: `Persist::create` errors and stores nothing. Import-roms renames
/// every match to a DAT name before persisting, so the guard has no route
/// through the command and is exercised directly here.
#[cfg(unix)]
#[tokio::test]
async fn test_stored_path_skips_non_utf8() {
    use std::os::unix::ffi::OsStrExt;

    // given: a non-UTF-8 file already inside the ROM directory
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let bad_name = std::ffi::OsStr::from_bytes(b"\xff\xfe.rom");
    let bad_path = env.rom_directory.join(bad_name);
    tokio::fs::write(&bad_path, b"bytes").await.unwrap();
    let system = env.system().await;
    let progress_bar = ProgressBar::hidden();

    // when
    let romfile = CommonRomfile::from_path(&bad_path).unwrap();
    let error = romfile
        .create(
            &mut env.connection,
            &progress_bar,
            RomfileType::Romfile,
            Some(system.id),
        )
        .await
        .expect_err("a name that is not valid UTF-8 cannot be stored");

    // then: a clear error, no row stored, the file left where it is
    assert!(
        format!("{error:#}").contains("not valid UTF-8"),
        "unexpected error: {error:#}"
    );
    let romfiles = find_romfiles(&mut env.connection).await;
    assert!(romfiles.is_empty(), "nothing must be stored");
    assert!(bad_path.exists(), "the file is left where it is");
}

/// The same guard on `Persist::update`: a row keeps the path it has.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn test_updated_path_skips_non_utf8() {
    use std::os::unix::ffi::OsStrExt;

    // given an imported ROM whose file has been given such a name
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let rom = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom]).await;
    let romfile = env.single_romfile().await;
    let path = env.romfile_path(&romfile);
    let bad_path = path.with_file_name(std::ffi::OsStr::from_bytes(b"\xff\xfe.rom"));
    std::fs::rename(&path, &bad_path).unwrap();

    // when its row is updated
    let error = CommonRomfile::from_path(&bad_path)
        .unwrap()
        .update(&mut env.connection, &env.progress_bar, romfile.id)
        .await
        .expect_err("a name that is not valid UTF-8 cannot be stored");

    // then
    assert!(
        format!("{error:#}").contains("not valid UTF-8"),
        "unexpected error: {error:#}"
    );
    assert_eq!(env.single_romfile().await.path, romfile.path);
}

/// A file sent to the trash keeps its original bytes in the name: a lossy
/// stand-in would name a different file. The hash is appended all the same,
/// and only the database persist skips, because it stores text.
#[cfg(unix)]
#[tokio::test]
async fn test_trash_keeps_the_bytes() {
    use std::os::unix::ffi::OsStrExt;

    // given: a headered file, which the DAT does not match, under a name
    // that is not valid UTF-8
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let bytes = tokio::fs::read(env.fixture_source("Test Game (USA, Europe) (Headered).rom"))
        .await
        .unwrap();
    let bad_name = std::ffi::OsStr::from_bytes(b"\xff\xfe.rom");
    let bad_path = env.tmp_directory.join(bad_name);
    tokio::fs::write(&bad_path, &bytes).await.unwrap();

    let system = env.system().await;

    // when
    let result = import_other(
        &mut env.connection,
        &env.progress_bar,
        &Some(&system),
        &None,
        &HashSet::new(),
        CommonRomfile::from_path(&bad_path).unwrap(),
        true,
        false,
        UnattendedMode::Skip,
        false,
    )
    .await;

    // then: the persist skips with a clear error…
    let error = result.expect_err("a name that is not valid UTF-8 cannot be stored");
    assert!(
        format!("{error:#}").contains("not valid UTF-8"),
        "unexpected error: {error:#}"
    );
    let romfiles = find_romfiles(&mut env.connection).await;
    assert!(romfiles.is_empty(), "nothing must be stored");

    // …and the file reached the trash under its own bytes with the hash
    let trashed = env
        .rom_directory
        .join("Trash")
        .join("Invalid")
        .join(std::ffi::OsStr::from_bytes(b"\xff\xfe [crc:eaf1089a].rom"));
    assert!(
        trashed.is_file(),
        "expected the file trashed with its bytes kept, found nothing at {}",
        trashed.display()
    );
    assert!(!bad_path.exists(), "the file was moved, not copied");
}
