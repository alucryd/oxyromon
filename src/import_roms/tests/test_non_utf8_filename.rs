use super::*;
use crate::test_support::TestEnv;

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
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();

    // when
    env.run(&["import-roms", incoming.to_str().unwrap()])
        .await
        .unwrap();

    // then: the file matched by hash and was moved to the DAT's name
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
    assert_eq!(
        romfile.path,
        system_directory
            .join("Test Game (USA, Europe).rom")
            .strip_prefix(&env.rom_directory)
            .unwrap()
            .as_os_str()
            .to_str()
            .unwrap(),
    );
    assert!(env.rom_directory.join(&romfile.path).is_file());
    assert!(!bad_path.exists());
    assert_eq!(rom.romfile_id, Some(romfile.id));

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
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();

    // when
    env.run(&["import-roms", incoming.to_str().unwrap()])
        .await
        .unwrap();

    // then: matched by hash and stored under the DAT's zip name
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
    assert_eq!(games.first().unwrap().name, "Test Game (USA, Europe)");
    assert_eq!(roms.first().unwrap().name, "Test Game (USA, Europe).rom");

    let romfile = romfiles.first().unwrap();
    assert_eq!(
        romfile.path,
        system_directory
            .join("Test Game (USA, Europe).zip")
            .strip_prefix(&env.rom_directory)
            .unwrap()
            .as_os_str()
            .to_str()
            .unwrap(),
    );
    assert!(env.rom_directory.join(&romfile.path).is_file());
    assert!(!bad_path.exists());
    assert_eq!(roms.first().unwrap().romfile_id, Some(romfile.id));
}
