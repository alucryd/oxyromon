use super::*;

/// Another connection keeps the write lock for longer than a write waits: the
/// conversion fails, and the next one is not stopped by the file it extracted.
async fn assert_converted_once_unlocked(extension: &str) {
    // given
    let (mut env, path) = chd_of_one_file(extension).await;
    sqlx::query("PRAGMA busy_timeout = 0")
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let mut other = other_connection(&mut env).await;
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut other)
        .await
        .unwrap();
    let args = ["convert-roms", "-f", "ORIGINAL", "-a"];

    // when
    let error = env.run(&args).await.unwrap_err();
    sqlx::query("ROLLBACK").execute(&mut other).await.unwrap();
    env.run(&args).await.unwrap();

    // then
    assert!(format!("{error:#}").contains("locked"), "{error:#}");
    assert!(path.is_file());
    assert!(!path.with_extension(CHD_EXTENSION).exists());
}

/// The database knows a file, gone since, by the path the CHD is extracted to:
/// the conversion fails, and leaves nothing there.
async fn assert_not_left_behind(extension: &str) {
    // given
    let (mut env, path) = chd_of_one_file(extension).await;
    let system = env.system().await;
    let stored_path = env.stored_path(&path);
    create_romfile(
        &mut env.connection,
        &stored_path,
        1,
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();

    // when
    let error = env
        .run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap_err();

    // then
    assert!(
        format!("{error:#}").contains("Failed to store"),
        "{error:#}"
    );
    assert!(!path.exists());
    assert!(path.with_extension(CHD_EXTENSION).is_file());
}

#[tokio::test]
async fn test_locked_single_track() {
    assert_converted_once_unlocked(BIN_EXTENSION).await;
}

#[tokio::test]
async fn test_locked_iso() {
    assert_converted_once_unlocked(ISO_EXTENSION).await;
}

#[tokio::test]
async fn test_known_path_single_track() {
    assert_not_left_behind(BIN_EXTENSION).await;
}

#[tokio::test]
async fn test_known_path_iso() {
    assert_not_left_behind(ISO_EXTENSION).await;
}

/// Several tracks are extracted to their ROMs' names, where they may have
/// replaced files: they stay, and the next run writes them again. A file by the
/// CHD's name is not in their way.
#[tokio::test]
async fn test_known_path_multiple_tracks() {
    // given
    let mut env = TestEnv::with_dat(DAT).await;
    for fixture in [
        "Test Game (USA, Europe) (Multiple Tracks).chd",
        "Test Game (USA, Europe) (Multiple Tracks).cue",
    ] {
        let path = env.fixture(fixture).await;
        env.import_roms(&[&path]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let [chd, stray, track_1, track_2] = [".chd", ".bin", " (Track 01).bin", " (Track 02).bin"]
        .map(|end| system_directory.join(format!("Test Game (USA, Europe) (CUE BIN){end}")));
    std::fs::write(&stray, b"stray").unwrap();
    let stored_path = env.stored_path(&track_2);
    let known_id = create_romfile(
        &mut env.connection,
        &stored_path,
        1,
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();
    let args = ["convert-roms", "-f", "ORIGINAL", "-a"];

    // when
    let error = env.run(&args).await.unwrap_err();

    // then
    assert!(
        format!("{error:#}").contains("Failed to store"),
        "{error:#}"
    );
    for path in [&chd, &track_1, &track_2] {
        assert!(path.is_file(), "{}", path.display());
    }

    // when
    delete_romfile_by_id(&mut env.connection, known_id).await;
    env.run(&args).await.unwrap();

    // then
    assert!(!chd.exists());
    assert!(track_1.is_file() && track_2.is_file());
    assert_eq!(std::fs::read(&stray).unwrap(), b"stray");
}

/// Another run converted the game before the storing failed: the file is that
/// run's, and stays.
#[tokio::test]
async fn test_converted_by_another_run() {
    // given
    let (mut env, path) = chd_of_one_file(ISO_EXTENSION).await;
    let chd_romfile = env.single_romfile().await;
    std::fs::write(&path, b"iso").unwrap();
    let file = CommonRomfile::from_path(&path).unwrap();
    let stored_path = env.stored_path(&path);
    update_romfile(
        &mut env.connection,
        chd_romfile.id,
        &stored_path,
        3,
        chd_romfile.system_id,
    )
    .await
    .unwrap();

    // when
    let error = or_delete(
        &mut env.connection,
        &env.progress_bar,
        &[file],
        &chd_romfile,
        Err(anyhow::anyhow!("database is locked")),
    )
    .await
    .unwrap_err();

    // then
    assert_eq!(error.to_string(), "database is locked");
    assert!(path.is_file());
}

/// Another run deleted the file, which it had extracted too, as it could not
/// store its row: nothing is stored, as the CHD is the game's only file.
#[tokio::test]
async fn test_deleted_by_another_run() {
    // given
    let (mut env, path) = chd_of_one_file(ISO_EXTENSION).await;
    let chd_romfile = env.single_romfile().await;
    std::fs::write(&path, b"iso").unwrap();
    let file = CommonRomfile::from_path(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();

    // when
    let transaction = begin_storing(&mut env.connection, &progress_bar, &[file], &chd_romfile)
        .await
        .unwrap();

    // then
    assert!(transaction.is_none());
    let output = term.contents();
    assert!(
        output.contains("Extracted file deleted meanwhile"),
        "{output}"
    );
}

/// The new file cannot be deleted either: the error is still the one that kept
/// its row from being stored.
#[tokio::test]
async fn test_failed_deletion() {
    // given
    let (mut env, _) = chd_of_one_file(ISO_EXTENSION).await;
    let chd_romfile = env.single_romfile().await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    let missing = CommonRomfile::from_path(&"missing.iso").unwrap();

    // when
    let error = or_delete(
        &mut env.connection,
        &progress_bar,
        &[missing],
        &chd_romfile,
        Err(anyhow::anyhow!("database is locked")),
    )
    .await
    .unwrap_err();

    // then
    assert_eq!(error.to_string(), "database is locked");
    let output = term.contents();
    assert!(
        output.contains("Failed to delete \"missing.iso\""),
        "{output}"
    );
}
