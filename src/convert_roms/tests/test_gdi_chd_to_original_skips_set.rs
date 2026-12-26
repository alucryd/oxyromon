use super::*;

/// A library of "Game A" and "Game B", GDI sets in CHDs, and its directory.
async fn sets_in_chds() -> (TestEnv, PathBuf) {
    let sets = [("Game A", 1), ("Game B", 2)]
        .map(|(game, seed)| (game, gdi_files(game, BIN_EXTENSION, seed)));
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    convert_all(&mut env, &["CHD"]).await;
    assert!(system_directory.join("Game A.chd").is_file());
    (env, system_directory)
}

/// Converts the library to `ORIGINAL`, without the check, and checks that "Game A"
/// is skipped with `warning`, its files and rows as they were, and not "Game B".
async fn assert_skipped(env: &mut TestEnv, system_directory: &Path, warning: &str) {
    let before = game_state(env, "Game A").await;

    let output = convert_all(env, &["ORIGINAL", "--no-check"]).await;

    assert!(output.contains(warning), "{output}");
    // the slow work was not done first
    let moving = format!("Moving to \"{}", system_directory.join("Game A").display());
    assert!(!output.contains(&moving), "{output}");
    assert_eq!(game_state(env, "Game A").await, before);
    assert!(!system_directory.join("Game B.chd").exists());
    assert!(system_directory.join("Game B 3.bin").is_file());
}

#[tokio::test]
async fn test_existing_track() {
    let (mut env, system_directory) = sets_in_chds().await;
    std::fs::write(system_directory.join("Game A 3.bin"), b"stray").unwrap();

    assert_skipped(
        &mut env,
        &system_directory,
        "Game A 3.bin\" already exists, skipping",
    )
    .await;
}

/// The CHD is the only file that has the tracks: a damaged one stays, even without
/// the check.
#[tokio::test]
async fn test_other_tracks() {
    let (mut env, system_directory) = sets_in_chds().await;
    let folder = env.tmp_directory.join("other");
    std::fs::create_dir(&folder).unwrap();
    for (name, data) in gdi_files("Game A", BIN_EXTENSION, 3) {
        std::fs::write(folder.join(name), data).unwrap();
    }
    let chd_path = system_directory.join("Game A.chd");
    std::fs::remove_file(&chd_path).unwrap();
    crate::test_support::create_cd_chd(&folder.join("Game A.gdi"), &chd_path).await;

    assert_skipped(
        &mut env,
        &system_directory,
        "Failed to extract the GDI tracks of \"Sega - Dreamcast/Game A.chd\": CHD track mismatch: \"Game A 1.bin\", skipping",
    )
    .await;
}

#[tokio::test]
async fn test_track_count() {
    let (mut env, system_directory) = sets_in_chds().await;
    let system = env.system().await;
    let rom = env
        .roms_with_romfiles(&system)
        .await
        .into_iter()
        .find(|rom| rom.name == "Game A 3.bin")
        .unwrap();
    update_rom_romfile(&mut env.connection, rom.id, None).await;
    // as a conversion of incomplete games, which an import makes, would
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let before = contents(&system_directory);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    let opts = ConvertOpts {
        recompress: false,
        diff: false,
        check: true,
        prompt_for_parents: false,
    };
    let game = games.into_iter().find(|game| game.name == "Game A");

    convert_system(
        &mut env.connection,
        &progress_bar,
        system,
        "ORIGINAL",
        game.into_iter().collect(),
        &opts,
    )
    .await
    .unwrap();

    let output = term.contents();
    assert!(
        output.contains("CHD track count mismatch: expected 2, got 3, skipping"),
        "{output}"
    );
    assert_eq!(contents(&system_directory), before);
}

/// The tracks would go to `Trash`, beside the damaged sheet.
#[tokio::test]
async fn test_sheet_in_trash() {
    let (mut env, system_directory) = sets_in_chds().await;
    env.corrupt(&system_directory.join("Game A.gdi")).await;
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert!(system_directory.join("Trash").join("Game A.gdi").is_file());

    assert_skipped(
        &mut env,
        &system_directory,
        "Game A.gdi\" is in the trash but not \"Sega - Dreamcast/Game A.chd\", skipping",
    )
    .await;
}
