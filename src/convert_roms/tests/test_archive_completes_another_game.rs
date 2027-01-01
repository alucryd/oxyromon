use super::*;

/// A library whose games "Game A" and "Game B" list these files, the first linked to a
/// ZIP that holds `files`, and its directory.
async fn first_game_in_zip(
    system: &str,
    files: &[(&str, &[u8])],
    others: &[(&str, &[u8])],
) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [("Game A", files), ("Game B", others)];
    env.import_games_dat(system, "1", &games).await;
    let path = env.tmp_directory.join("Game A.zip");
    write_zip(&path, files, zip::CompressionMethod::Stored);
    import(&mut env, &path).await;
    assert_complete(&mut env, &["Game A"]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    assert!(directory.join("Game A.zip").is_file());
    (env, directory)
}

async fn import(env: &mut TestEnv, path: &Path) {
    env.run(&["import-roms", "-u", "first", path.to_str().unwrap()])
        .await
        .unwrap();
}

async fn assert_complete(env: &mut TestEnv, names: &[&str]) {
    let mut complete: Vec<String> = find_games(&mut env.connection)
        .await
        .into_iter()
        .filter(|game| game.completion == Completion::Full as i64)
        .map(|game| game.name)
        .collect();
    complete.sort();
    assert_eq!(complete, names);
}

/// The ZIP stays when the first game is converted, completes the second once imported,
/// and goes when that one is converted too.
async fn assert_zip_completes_both(system: &str, format: &str, files: &[(&str, &[u8])]) {
    // given
    let (mut env, directory) = first_game_in_zip(system, files, files).await;
    let zip_path = directory.join("Game A.zip");

    // when
    let output = convert_all(&mut env, &[format]).await;

    // then
    assert!(output.contains("missing files of \"Game B\""), "{output}");
    assert!(zip_path.is_file());
    let romfiles = env.romfiles().await;
    assert!(romfiles.iter().all(|file| !file.path.ends_with("zip")));
    assert_complete(&mut env, &["Game A"]).await;

    // when
    import(&mut env, &zip_path).await;

    // then
    assert_complete(&mut env, &["Game A", "Game B"]).await;

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    env.run(&["config", "-s", "GAME_SUBFOLDERS", "always"])
        .await
        .unwrap();
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    convert_all(&mut env, &[format]).await;

    // then
    let paths = contents(&directory).into_keys();
    assert_eq!(
        paths.filter(|path| has_extension(path, "zip")).count(),
        0,
        "{:?}",
        contents(&directory).keys()
    );
    assert_all_complete(&mut env).await;
}

#[tokio::test]
async fn test_to_original() {
    let files: [(&str, &[u8]); 2] = [("a.iso", b"rom a"), ("b.iso", b"rom b")];
    assert_zip_completes_both("Test System", "ORIGINAL", &files).await;
}

#[tokio::test]
async fn test_gdi_set() {
    let files = gdi_files("", BIN_EXTENSION, 1);
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, data)| (&**name, &**data))
        .collect();
    for format in ["ORIGINAL", "CHD"] {
        assert_zip_completes_both("Sega - Dreamcast", format, &files).await;
    }
}

/// A track in common does not keep the archive: importing it would leave the other
/// game incomplete.
#[tokio::test]
async fn test_file_in_common() {
    let files = gdi_files("", BIN_EXTENSION, 1);
    let mut others = gdi_files("", BIN_EXTENSION, 2);
    others[3] = files[3].clone();
    let [files, others] = [&files, &others].map(|files| {
        let files = files.iter();
        files
            .map(|(name, data)| (&**name, &**data))
            .collect::<Vec<(&str, &[u8])>>()
    });
    for format in ["ORIGINAL", "CHD"] {
        // given
        let (mut env, directory) = first_game_in_zip("Sega - Dreamcast", &files, &others).await;

        // when
        convert_all(&mut env, &[format]).await;

        // then
        assert!(!directory.join("Game A.zip").exists(), "{format}");
        assert_complete(&mut env, &["Game A"]).await;
    }
}
