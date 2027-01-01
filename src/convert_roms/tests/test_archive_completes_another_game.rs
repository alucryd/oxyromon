use super::*;

/// A library whose games "Game A" and "Game B" list `files` and `others`, the first
/// linked to a ZIP of its files, with its directory and that ZIP.
async fn first_game_in_zip(
    system: &str,
    files: &[(&str, &[u8])],
    others: &[(&str, &[u8])],
) -> (TestEnv, PathBuf, PathBuf) {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [("Game A", files), ("Game B", others)];
    env.import_games_dat(system, "1", &games).await;
    let path = env.tmp_directory.join("Game A.zip");
    write_zip(&path, files, zip::CompressionMethod::Stored);
    import(&mut env, &path).await;
    assert_complete(&mut env, &["Game A"]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let zip_path = zips(&directory).pop().unwrap();
    (env, directory, zip_path)
}

fn zips(directory: &Path) -> Vec<PathBuf> {
    contents(directory)
        .into_keys()
        .filter(|path| has_extension(path, ZIP_EXTENSION))
        .collect()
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
async fn assert_zip_completes_both(
    system: &str,
    format: &str,
    files: &[(&str, &[u8])],
    others: &[(&str, &[u8])],
) {
    // given
    let (mut env, directory, zip_path) = first_game_in_zip(system, files, others).await;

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
    assert_eq!(zips(&directory), Vec::<PathBuf>::new());
    assert_all_complete(&mut env).await;
}

#[tokio::test]
async fn test_to_original() {
    let files: [(&str, &[u8]); 2] = [("a.iso", b"rom a"), ("b.iso", b"rom b")];
    assert_zip_completes_both("Test System", "ORIGINAL", &files, &files).await;
}

#[tokio::test]
async fn test_gdi_set() {
    let files = gdi_files("", BIN_EXTENSION, 1);
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, data)| (&**name, &**data))
        .collect();
    for format in ["ORIGINAL", "CHD"] {
        assert_zip_completes_both("Sega - Dreamcast", format, &files, &files).await;
    }
}

#[tokio::test]
async fn test_iso() {
    let data = synthetic_bytes(64 * 2048, 1, 0);
    let files: [(&str, &[u8]); 1] = [("a.iso", &data)];
    let others: [(&str, &[u8]); 1] = [("b.iso", &data)];
    for format in ["CHD", "CSO"] {
        assert_zip_completes_both("Test System", format, &files, &others).await;
    }
}

#[tokio::test]
async fn test_cue_bin() {
    let data = synthetic_bytes(64 * 2352, 1, 0);
    let sheet = b"FILE \"disc.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n";
    let files: [(&str, &[u8]); 2] = [("disc.cue", sheet), ("disc.bin", &data)];
    for format in ["CHD", "ORE"] {
        assert_zip_completes_both("Test System", format, &files, &files).await;
    }
}

#[tokio::test]
async fn test_nus_title() {
    let folder = TestEnv::new()
        .await
        .fixture_source("Test Game (USA) (Update)");
    let files = contents(&folder);
    let files: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(path, data)| (path.file_name().unwrap().to_str().unwrap(), &**data))
        .collect();
    assert_zip_completes_both("Test System", "ORE", &files, &files).await;
}

/// A ZIP converted to a 7Z goes: the new archive holds the same files.
#[tokio::test]
async fn test_to_another_archive() {
    // given
    let files: [(&str, &[u8]); 2] = [("a.iso", b"rom a"), ("b.iso", b"rom b")];
    let (mut env, _, zip_path) = first_game_in_zip("Test System", &files, &files).await;

    // when
    convert_all(&mut env, &["7Z"]).await;

    // then
    assert!(!zip_path.exists());
    assert_complete(&mut env, &["Game A"]).await;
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
        let (mut env, _, zip_path) = first_game_in_zip("Sega - Dreamcast", &files, &others).await;

        // when
        convert_all(&mut env, &[format]).await;

        // then
        assert!(!zip_path.exists(), "{format}");
        assert_complete(&mut env, &["Game A"]).await;
    }
}
