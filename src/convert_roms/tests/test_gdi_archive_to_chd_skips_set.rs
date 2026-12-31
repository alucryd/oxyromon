use super::*;

/// A library of "Game A", of these `files`, and "Game B", GDI sets in ZIPs, and its
/// directory.
async fn zipped_sets(files: GdiFiles) -> (TestEnv, PathBuf) {
    let sets = [
        ("Game A", files),
        ("Game B", gdi_files("Game B", BIN_EXTENSION, 2)),
    ];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    convert_all(&mut env, &["ZIP"]).await;
    assert_eq!(contents(&system_directory).len(), 2);
    (env, system_directory)
}

/// Converts the library to CHD with `flags`, and checks that "Game A" is skipped with
/// `warning`, its files and rows as they were, and not "Game B".
async fn assert_skipped(env: &mut TestEnv, directory: &Path, flags: &[&str], warning: &str) {
    let before = game_state(env, "Game A").await;

    let output = convert_all(env, &[&["CHD"], flags].concat()).await;

    assert!(output.contains(warning), "{output}");
    // the slow work was not done first
    let moving = format!("Moving to \"{}", directory.join("Game A").display());
    assert!(!output.contains(&moving), "{output}");
    assert_eq!(game_state(env, "Game A").await, before);
    assert!(directory.join("Game B.chd").is_file());
    assert!(!directory.join("Game B.zip").exists());
}

/// As [`assert_skipped`], with and without the check, the ZIP of "Game A" holding
/// these `entries` in place of its own.
async fn assert_archive_skipped(entries: &[(&str, &[u8])], warning: &str) {
    for flags in [&[][..], &["--no-check"]] {
        let (mut env, system_directory) = zipped_sets(gdi_files("Game A", BIN_EXTENSION, 1)).await;
        let path = system_directory.join("Game A.zip");
        write_zip(&path, entries, zip::CompressionMethod::Stored);
        assert_skipped(&mut env, &system_directory, flags, warning).await;
    }
}

fn as_entries(files: &GdiFiles) -> Vec<(&str, &[u8])> {
    let files = files.iter();
    files.map(|(name, data)| (&**name, &**data)).collect()
}

#[tokio::test]
async fn test_missing_file() {
    let files = gdi_files("Game A", BIN_EXTENSION, 1);
    for name in ["Game A.gdi", "Game A 3.bin", "Game A IP.BIN"] {
        let mut entries = as_entries(&files);
        entries.retain(|(entry, _)| *entry != name);
        let warning = format!("Failed to find \"{name}\" in \"");
        assert_archive_skipped(&entries, &warning).await;
    }
}

#[tokio::test]
async fn test_empty_archive() {
    assert_archive_skipped(&[], "skipping").await;
}

#[tokio::test]
async fn test_damaged_sheet() {
    let files = gdi_files("Game A", BIN_EXTENSION, 1);
    let mut entries = as_entries(&files);
    let sheet = String::from_utf8(files[0].1.clone()).unwrap();
    let sheet = sheet.replace("2 450", "2 460");
    entries[0].1 = sheet.as_bytes();
    let warning =
        "Failed to extract the GDI set of \"Sega - Dreamcast/Game A.zip\": Failed to check \"";
    assert_archive_skipped(&entries, warning).await;
}

/// The archive cannot be read as one.
#[tokio::test]
async fn test_damaged_archive() {
    let (mut env, system_directory) = zipped_sets(gdi_files("Game A", BIN_EXTENSION, 1)).await;
    env.truncate(&system_directory.join("Game A.zip"), 1000)
        .await;
    assert_skipped(&mut env, &system_directory, &[], "skipping").await;
    // the spinner of the action that failed stops
    assert_eq!(env.progress_bar.message(), "");
}

#[tokio::test]
async fn test_missing_archive() {
    let (mut env, system_directory) = zipped_sets(gdi_files("Game A", BIN_EXTENSION, 1)).await;
    std::fs::remove_file(system_directory.join("Game A.zip")).unwrap();
    assert_skipped(&mut env, &system_directory, &[], "skipping").await;
}

/// The check fails, whether the CHD would hold the file or not.
#[tokio::test]
async fn test_damaged_file() {
    for index in [1, 2] {
        let (mut env, system_directory) = zipped_sets(gdi_files("Game A", BIN_EXTENSION, 1)).await;
        let mut files = gdi_files("Game A", BIN_EXTENSION, 1);
        files[index].1[100] ^= 1;
        let path = system_directory.join("Game A.zip");
        write_zip(&path, &as_entries(&files), zip::CompressionMethod::Stored);
        let warning = "Integrity check failed, reverting conversion";
        assert_skipped(&mut env, &system_directory, &[], warning).await;
    }
}

#[tokio::test]
async fn test_existing_file() {
    for name in ["Game A.chd", "Game A/Game A.gdi", "Game A/Game A IP.BIN"] {
        let (mut env, system_directory) = zipped_sets(gdi_files("Game A", BIN_EXTENSION, 1)).await;
        std::fs::create_dir(system_directory.join("Game A")).unwrap();
        std::fs::write(system_directory.join(name), b"stray").unwrap();
        let warning = format!("{name}\" already exists, skipping");
        assert_skipped(&mut env, &system_directory, &["--no-check"], &warning).await;
    }
}

#[tokio::test]
async fn test_cue_sheet() {
    for extension in [BIN_EXTENSION, ISO_EXTENSION] {
        let mut files = gdi_files("Game A", extension, 1);
        files.push(("Game A.cue".to_owned(), b"FILE".to_vec()));
        let (mut env, system_directory) = zipped_sets(files).await;
        let warning =
            "\"Game A\" has a CUE sheet beside its GDI one, not converted to CHD, skipping";
        assert_skipped(&mut env, &system_directory, &[], warning).await;
    }
}

#[tokio::test]
async fn test_two_sheets() {
    let mut files = gdi_files("Game A", BIN_EXTENSION, 1);
    let mut sheet = files[0].1.clone();
    sheet.push(b'\n');
    files.push(("Game A 2.gdi".to_owned(), sheet));
    let (mut env, system_directory) = zipped_sets(files).await;
    let warning = "Multiple GDI sheets found, \"";
    assert_skipped(&mut env, &system_directory, &[], warning).await;
}

#[tokio::test]
async fn test_overlapping_tracks() {
    let mut files = gdi_files("Game A", BIN_EXTENSION, 1);
    let sheet = String::from_utf8(files[0].1.clone()).unwrap();
    files[0].1 = sheet.replace("2 450", "2 15").into_bytes();
    let (mut env, system_directory) = zipped_sets(files).await;
    let warning = "\"Game A 2.raw\" start before the end of \"Game A 1.bin\", skipping";
    assert_skipped(&mut env, &system_directory, &["--no-check"], warning).await;
}

/// A ROM of the set is loose beside its archive.
#[tokio::test]
async fn test_partly_archived() {
    let (mut env, system_directory) = zipped_sets(gdi_files("Game A", BIN_EXTENSION, 1)).await;
    let system = env.system().await;
    let files = gdi_files("Game A", BIN_EXTENSION, 1);
    let path = system_directory.join(&files[1].0);
    std::fs::write(&path, &files[1].1).unwrap();
    let romfile_id = CommonRomfile::from_path(&path)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            Some(system.id),
        )
        .await
        .unwrap();
    let roms = env.roms_with_romfiles(&system).await;
    let rom = roms.iter().find(|rom| rom.name == files[1].0).unwrap();
    update_rom_romfile(&mut env.connection, rom.id, Some(romfile_id)).await;

    let warning = "\"Game A\" is not whole in one archive, skipping";
    assert_skipped(&mut env, &system_directory, &[], warning).await;
}

/// An import converts a game before its sheet, the other tracks of an ISO one, or
/// `IP.BIN` are there.
#[tokio::test]
async fn test_incomplete_set() {
    for is_missing in [
        |name: &str| name == "Game A IP.BIN",
        |name: &str| name != "Game A 1.iso",
    ] {
        // given
        let sets = [("Game A", gdi_files("Game A", ISO_EXTENSION, 1))];
        let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
        convert_all(&mut env, &["ZIP"]).await;
        let system = env.system().await;
        for rom in env.roms_with_romfiles(&system).await {
            if is_missing(&rom.name) {
                update_rom_romfile(&mut env.connection, rom.id, None).await;
            }
        }
        let before = snapshot(&system_directory);

        // when
        let output = convert_incomplete(&mut env, "CHD").await;

        // then
        let warning = "\"Game A\" is not whole in one archive, skipping";
        assert!(output.contains(warning), "{output}");
        assert_eq!(snapshot(&system_directory), before);
    }
}
