use super::*;

/// Converts the library to ZIP with `flags`, and checks that "Game A" is skipped with
/// `warning`, its files and rows as they were, and not "Game B".
async fn assert_skipped(env: &mut TestEnv, directory: &Path, flags: &[&str], warning: &str) {
    let before = game_state(env, "Game A").await;

    let output = convert_all(env, &[&["ZIP"], flags].concat()).await;

    assert!(output.contains(warning), "{output}");
    // no archive was put beside the CHD, not even under a private name
    let moving = format!("Moving to \"{}", directory.join("Game A").display());
    assert!(!output.contains(&moving), "{output}");
    assert_eq!(game_state(env, "Game A").await, before);
    assert!(directory.join("Game B.zip").is_file());
    assert!(!directory.join("Game B.chd").exists());
}

/// The archive is neither added to nor deleted.
#[tokio::test]
async fn test_existing_archive() {
    let (mut env, system_directory) = sets_in_chds().await;
    write_zip(
        &system_directory.join("Game A.zip"),
        &[("other.bin", b"other")],
        zip::CompressionMethod::Stored,
    );
    let warning = "Game A.zip\" already exists, skipping";
    assert_skipped(&mut env, &system_directory, &[], warning).await;
}

/// The archive would be the only file to have the sheet, so it is checked even without
/// the check.
#[tokio::test]
async fn test_damaged_sheet() {
    let (mut env, system_directory) = sets_in_chds().await;
    let path = system_directory.join("Game A/Game A.gdi");
    let sheet = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, sheet.replace("2 450", "2 460")).unwrap();
    let warning =
        "Failed to pack the GDI set of \"Sega - Dreamcast/Game A.chd\": Failed to check \"";
    assert_skipped(&mut env, &system_directory, &["--no-check"], warning).await;
}

#[tokio::test]
async fn test_damaged_companion() {
    let (mut env, system_directory) = sets_in_chds().await;
    env.corrupt(&system_directory.join("Game A/Game A IP.BIN"))
        .await;
    let warning = "Integrity check failed, reverting conversion";
    assert_skipped(&mut env, &system_directory, &[], warning).await;
}

#[tokio::test]
async fn test_missing_file() {
    for name in ["Game A/Game A.gdi", "Game A/Game A IP.BIN", "Game A.chd"] {
        let (mut env, system_directory) = sets_in_chds().await;
        std::fs::remove_file(system_directory.join(name)).unwrap();
        assert_skipped(&mut env, &system_directory, &["--no-check"], "skipping").await;
    }
}

/// The CHD is one of other tracks, or none at all.
#[tokio::test]
async fn test_damaged_chd() {
    let (mut env, system_directory) = sets_in_chds().await;
    let folder = env.tmp_directory.join("other");
    std::fs::create_dir(&folder).unwrap();
    for (name, data) in gdi_files("Game A", BIN_EXTENSION, 3) {
        std::fs::write(folder.join(name), data).unwrap();
    }
    let chd_path = system_directory.join("Game A.chd");
    std::fs::remove_file(&chd_path).unwrap();
    crate::test_support::create_cd_chd(&folder.join("Game A.gdi"), &chd_path).await;
    let warning = "CHD track mismatch: \"Game A 1.bin\", skipping";
    assert_skipped(&mut env, &system_directory, &["--no-check"], warning).await;

    let (mut env, system_directory) = sets_in_chds().await;
    std::fs::write(system_directory.join("Game A.chd"), b"damaged").unwrap();
    assert_skipped(&mut env, &system_directory, &[], "skipping").await;
}

/// A file of the set in `Trash` would come back in the archive,
/// or take the good ones there.
#[tokio::test]
async fn test_partly_in_trash() {
    for name in ["Game A/Game A.gdi", "Game A/Game A IP.BIN", "Game A.chd"] {
        let (mut env, system_directory) = sets_in_chds().await;
        let path = env.trash(&system_directory.join(name)).await;
        let name = path.file_name().unwrap().display();
        let warning = format!("Trash/{name}\" is in the trash but not \"");
        assert_skipped(&mut env, &system_directory, &["--no-check"], &warning).await;
    }
}

/// The DAT lists a CUE sheet too, which the library has or not.
#[tokio::test]
async fn test_cue_sheet() {
    for is_imported in [false, true] {
        // given
        let mut files = gdi_files("Game A", BIN_EXTENSION, 1);
        files.push(("Game A.cue".to_owned(), b"FILE".to_vec()));
        let (mut env, system_directory) = loose_gdi_sets("never", &[("Game A", files)]).await;
        let system = env.system().await;
        let chd_path = system_directory.join("Game A.chd");
        crate::test_support::create_cd_chd(&system_directory.join("Game A/Game A.gdi"), &chd_path)
            .await;
        let romfile_id = CommonRomfile::from_path(&chd_path)
            .unwrap()
            .create(
                &mut env.connection,
                &env.progress_bar,
                RomfileType::Romfile,
                Some(system.id),
            )
            .await
            .unwrap();
        for rom in env.roms_with_romfiles(&system).await {
            if rom.name.starts_with("Game A ") && !rom.name.ends_with("IP.BIN") {
                update_rom_romfile(&mut env.connection, rom.id, Some(romfile_id)).await;
            } else if rom.name == "Game A.cue" && !is_imported {
                update_rom_romfile(&mut env.connection, rom.id, None).await;
            }
        }
        let before = snapshot(&system_directory);

        // when
        let output = convert_incomplete(&mut env, "ZIP").await;

        // then
        let warning = if is_imported {
            "Other ROMs beside \"Sega - Dreamcast/Game A.chd\""
        } else {
            "\"Game A\" has a CUE sheet beside its GDI one, not converted to ZIP, skipping"
        };
        assert!(output.contains(warning), "{output}");
        assert_eq!(snapshot(&system_directory), before);
    }
}

/// The file that the row of a companion leads to is an archive, which would be packed
/// in its place.
#[tokio::test]
async fn test_companion_in_archive() {
    let (mut env, system_directory) = sets_in_chds().await;
    let path = system_directory.join("Game A/Game A IP.BIN");
    let data = std::fs::read(&path).unwrap();
    let zip_path = system_directory.join("Game A/Game A IP.zip");
    write_zip(
        &zip_path,
        &[("Game A IP.BIN", &data)],
        zip::CompressionMethod::Stored,
    );
    std::fs::remove_file(&path).unwrap();
    let [stored_path, stored_zip_path] = [&path, &zip_path].map(|path| env.stored_path(path));
    sqlx::query("UPDATE romfiles SET path = ? WHERE path = ?")
        .bind(stored_zip_path)
        .bind(stored_path)
        .execute(&mut *env.connection)
        .await
        .unwrap();

    let warning = "\"Game A IP.BIN\" is not loose beside \"Sega - Dreamcast/Game A.chd\", skipping";
    assert_skipped(&mut env, &system_directory, &["--no-check"], warning).await;
}

/// A track alone is in a CHD of its own, as an ISO's.
#[tokio::test]
async fn test_track_alone_in_chd() {
    for format in ["ZIP", "7Z"] {
        let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        let disc_path = system_directory.join("z disc.iso");
        let mut before = contents(&system_directory);
        assert!(before.remove(&disc_path).is_some());

        let output = convert_all(&mut env, &[format]).await;

        assert!(output.contains("Other ROMs beside \""), "{output}");
        let mut after = contents(&system_directory);
        let archive_name = format!("Test Game (USA).{}", format.to_lowercase());
        assert!(after.remove(&system_directory.join(archive_name)).is_some());
        assert_eq!(after, before);
    }
}

#[tokio::test]
async fn test_chd_with_child() {
    // given
    let (mut env, system_directory) = sets_in_chds().await;
    let romfiles = env.romfiles().await;
    let [parent, child] = ["Game A.chd", "Game B.gdi"].map(|name| {
        let romfile = romfiles.iter().find(|romfile| romfile.path.ends_with(name));
        romfile.unwrap().id
    });
    let mut other = other_connection(&mut env).await;
    let before = contents(&system_directory);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    // stored while the archive is made
    term.on_text("Moving to", move || {
        block_on(async move { update_romfile_parent(&mut other, child, Some(parent)).await })
    });

    // when
    env.run(&["convert-roms", "-a", "-f", "ZIP", "--game-exact", "Game A"])
        .await
        .unwrap();

    // then
    let output = term.contents();
    assert!(output.contains("CHD has children, skipping"), "{output}");
    assert_eq!(contents(&system_directory), before);
}
