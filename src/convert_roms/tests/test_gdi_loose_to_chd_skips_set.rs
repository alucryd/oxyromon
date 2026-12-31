use super::*;

/// Converts two sets to CHD, "Game A" of these `files` and changed by `change`,
/// without the check, which would not let its tracks go. Checks that it is skipped
/// with `warning`, its files and rows as they were, and "Game B" converted.
async fn assert_skipped(files: GdiFiles, change: impl FnOnce(&Path), warning: &str) {
    // given
    let sets = [
        ("Game A", files),
        ("Game B", gdi_files("Game B", BIN_EXTENSION, 2)),
    ];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    change(&system_directory);
    let before = game_state(&mut env, "Game A").await;

    // when
    let output = convert_all(&mut env, &["CHD", "--no-check"]).await;

    // then
    assert!(output.contains(warning), "{output}");
    // the slow work was not done first
    let moving = format!("Moving to \"{}", system_directory.join("Game A").display());
    assert!(!output.contains(&moving), "{output}");
    assert_eq!(game_state(&mut env, "Game A").await, before);
    assert!(system_directory.join("Game B.chd").is_file());
}

/// The files of "Game A", its sheet's text `from` being `to`.
fn files_with_sheet(from: &str, to: &str) -> GdiFiles {
    let mut files = gdi_files("Game A", BIN_EXTENSION, 1);
    let sheet = String::from_utf8(files[0].1.clone()).unwrap();
    assert!(sheet.contains(from));
    files[0].1 = sheet.replacen(from, to, 1).into_bytes();
    files
}

/// chd-rs takes the last track, when it is missing, for an empty one.
#[tokio::test]
async fn test_missing_track() {
    for name in ["Game A 2.raw", "Game A 3.bin"] {
        assert_skipped(
            gdi_files("Game A", BIN_EXTENSION, 1),
            |directory| std::fs::remove_file(directory.join("Game A").join(name)).unwrap(),
            &format!("Game A.gdi\" does not have \"{name}\" beside it, skipping"),
        )
        .await;
    }
}

#[tokio::test]
async fn test_damaged_sheet() {
    assert_skipped(
        gdi_files("Game A", BIN_EXTENSION, 1),
        |directory| {
            let path = directory.join("Game A/Game A.gdi");
            let sheet = std::fs::read_to_string(&path).unwrap();
            std::fs::write(path, sheet.replace("2 450", "2 460")).unwrap();
        },
        "Failed to check \"",
    )
    .await;
}

#[tokio::test]
async fn test_missing_sheet() {
    assert_skipped(
        gdi_files("Game A", BIN_EXTENSION, 1),
        |directory| std::fs::remove_file(directory.join("Game A/Game A.gdi")).unwrap(),
        "Failed to check \"",
    )
    .await;
}

#[tokio::test]
async fn test_sheet_listing_another_track() {
    assert_skipped(
        files_with_sheet("Game A 3.bin", "Game A 4.bin"),
        |_| {},
        "Game A.gdi\" cannot be read or lists a track its game lacks, skipping",
    )
    .await;
}

#[tokio::test]
async fn test_sector_size_chd_rs_does_not_read() {
    let files = files_with_sheet("4 2352", "4 2336");
    assert_skipped(files.clone(), |_| {}, "2336").await;

    // the spinner of the action that failed stops
    let (mut env, _) = loose_gdi_sets("never", &[("Game A", files)]).await;
    convert_all(&mut env, &["CHD"]).await;
    assert_eq!(env.progress_bar.message(), "");
}

#[tokio::test]
async fn test_two_sheets() {
    let mut files = gdi_files("Game A", BIN_EXTENSION, 1);
    let mut sheet = files[0].1.clone();
    sheet.push(b'\n');
    files.push(("Game A 2.gdi".to_owned(), sheet));
    assert_skipped(files, |_| {}, "Multiple GDI sheets found, \"").await;
}

/// Whether its tracks alone would make it an ISO or a CUE/BIN game.
#[tokio::test]
async fn test_cue_sheet() {
    for extension in [BIN_EXTENSION, ISO_EXTENSION] {
        let mut files = gdi_files("Game A", extension, 1);
        files.push(("Game A.cue".to_owned(), b"FILE".to_vec()));
        assert_skipped(
            files,
            |_| {},
            "\"Game A\" has a CUE sheet beside its GDI one, not converted to CHD",
        )
        .await;
    }
}

/// An import converts a game before its CUE sheet is there.
#[tokio::test]
async fn test_missing_cue_sheet() {
    // given
    let mut files = gdi_files("Game A", BIN_EXTENSION, 1);
    files.push(("Game A.cue".to_owned(), b"FILE".to_vec()));
    let (mut env, system_directory) = loose_gdi_sets("never", &[("Game A", files)]).await;
    let system = env.system().await;
    let roms = env.roms_with_romfiles(&system).await;
    let cue_rom = roms.iter().find(|rom| rom.name == "Game A.cue").unwrap();
    update_rom_romfile(&mut env.connection, cue_rom.id, None).await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let before = contents(&system_directory);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    let opts = ConvertOpts {
        recompress: false,
        diff: false,
        check: true,
        prompt_for_parents: false,
    };

    // when
    convert_system(
        &mut env.connection,
        &progress_bar,
        system,
        "CHD",
        games,
        &opts,
    )
    .await
    .unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains(
            "\"Game A\" has a CUE sheet beside its GDI one, not converted to CHD, skipping"
        ),
        "{output}"
    );
    assert_eq!(contents(&system_directory), before);
}

/// chd-rs would leave the sectors that two tracks share out of the first one.
#[tokio::test]
async fn test_overlapping_tracks() {
    for (from, to, track, previous) in [
        ("2 450", "2 15", "Game A 2.raw", "Game A 1.bin"),
        ("3 45000", "3 449", "Game A 3.bin", "Game A 2.raw"),
    ] {
        assert_skipped(
            files_with_sheet(from, to),
            |_| {},
            &format!(
                "Game A.gdi\" has \"{track}\" start before the end of \"{previous}\", skipping"
            ),
        )
        .await;
    }
}

#[tokio::test]
async fn test_tracks_without_a_gap_convert() {
    let files = files_with_sheet("2 450", "2 16");
    let (mut env, system_directory) = loose_gdi_sets("never", &[("Game A", files)]).await;
    let before = contents(&system_directory);

    convert_all(&mut env, &["CHD"]).await;
    assert!(system_directory.join("Game A.chd").is_file());

    convert_all(&mut env, &["ORIGINAL"]).await;
    assert_eq!(contents(&system_directory), before);
}

#[cfg(unix)]
#[tokio::test]
async fn test_existing_link_to_nothing() {
    assert_skipped(
        gdi_files("Game A", BIN_EXTENSION, 1),
        |directory| std::os::unix::fs::symlink("none", directory.join("Game A.chd")).unwrap(),
        "Game A.chd\" already exists, skipping",
    )
    .await;
}

#[tokio::test]
async fn test_existing_chd() {
    assert_skipped(
        gdi_files("Game A", BIN_EXTENSION, 1),
        |directory| std::fs::write(directory.join("Game A.chd"), b"stray").unwrap(),
        "Game A.chd\" already exists, skipping",
    )
    .await;
}

/// The check fails, as a track is damaged.
#[tokio::test]
async fn test_damaged_track() {
    // given
    let sets = [("Game A", gdi_files("Game A", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    env.corrupt(&system_directory.join("Game A/Game A 1.bin"))
        .await;
    let before = game_state(&mut env, "Game A").await;

    // when
    let output = convert_all(&mut env, &["CHD"]).await;

    // then
    assert!(output.contains("Integrity check failed"), "{output}");
    assert_eq!(game_state(&mut env, "Game A").await, before);
}
