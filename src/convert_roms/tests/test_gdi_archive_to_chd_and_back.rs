use super::*;

/// The bytes of each ROM of the library, read from the archive its row leads to.
async fn archived_files(env: &mut TestEnv) -> BTreeMap<String, Vec<u8>> {
    let system = env.system().await;
    let romfiles = env.romfiles().await;
    let mut files = BTreeMap::new();
    for rom in env.roms_with_romfiles(&system).await {
        let romfile = romfiles.iter().find(|file| Some(file.id) == rom.romfile_id);
        let path = env.romfile_path(romfile.unwrap());
        files.insert(
            rom.name.clone(),
            archive::read_rom(&path, &rom).await.unwrap(),
        );
    }
    files
}

/// Converts a set in an archive of `format` to CHD, back to `format` and to its files
/// with `flags`, sorting in between, and checks the files and rows after each step.
async fn assert_round_trip(format: &str, subfolders: &str, extension: &str, flags: &[&str]) {
    // given
    let files = gdi_files("", extension, 1);
    let expected: BTreeMap<String, Vec<u8>> = files.iter().cloned().collect();
    let (mut env, system_directory) = loose_gdi_sets(subfolders, &[("Game", files)]).await;
    let before = contents(&system_directory);
    convert_all(&mut env, &[format]).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_eq!(contents(&system_directory).len(), 1);

    // when
    let output = convert_all(&mut env, &[&["CHD"], flags].concat()).await;

    // then
    assert!(!output.contains("skipping"), "{output}");
    let loose = contents(&system_directory);
    let names: Vec<&str> = loose
        .keys()
        .map(|path| path.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(names, ["Game.chd", "IP.BIN", "disc.gdi"]);
    for (path, data) in &loose {
        let name = path.file_name().unwrap().to_str().unwrap();
        assert!(name == "Game.chd" || *data == expected[name], "{name}");
    }
    assert_eq!(env.romfiles().await.len(), 3);
    assert_all_complete(&mut env).await;

    // when
    let state = snapshot(&system_directory);
    let output = convert_all(&mut env, &[&["CHD"], flags].concat()).await;

    // then
    assert!(!output.contains("skipping"), "{output}");
    assert_eq!(snapshot(&system_directory), state);

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    let chd_path = contents(&system_directory)
        .into_keys()
        .find(|path| path.ends_with("Game.chd"))
        .unwrap();
    let output = convert_all(&mut env, &[&[format], flags].concat()).await;

    // then
    assert!(!output.contains("skipping"), "{output}");
    let archive_path = chd_path.with_extension(format.to_lowercase());
    // the sheet's folder went with it, unless the archive is there
    let mut paths = vec![archive_path.clone()];
    if archive_path.parent().unwrap() != system_directory {
        paths.insert(0, archive_path.parent().unwrap().to_path_buf());
    }
    let state = snapshot(&system_directory);
    assert!(state.iter().map(|(path, ..)| path).eq(&paths), "{state:?}");
    assert_eq!(archived_files(&mut env).await, expected);
    assert_eq!(env.romfiles().await.len(), 1);
    assert_all_complete(&mut env).await;

    // when
    let output = convert_all(&mut env, &[&[format], flags].concat()).await;

    // then
    assert!(!output.contains("skipping"), "{output}");
    assert_eq!(snapshot(&system_directory), state);

    // when
    convert_all(&mut env, &["ORIGINAL"]).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    assert_eq!(contents(&system_directory), before);
    assert_all_complete(&mut env).await;
}

#[tokio::test]
async fn test_zip_of_bin_tracks() {
    assert_round_trip("ZIP", "never", BIN_EXTENSION, &[]).await;
}

#[tokio::test]
async fn test_zip_of_iso_tracks() {
    assert_round_trip("ZIP", "never", ISO_EXTENSION, &[]).await;
}

#[tokio::test]
async fn test_sevenzip_of_bin_tracks() {
    assert_round_trip("7Z", "never", BIN_EXTENSION, &[]).await;
}

#[tokio::test]
async fn test_sevenzip_of_iso_tracks() {
    assert_round_trip("7Z", "never", ISO_EXTENSION, &[]).await;
}

/// `sort-roms` gives the sheet and its companion a folder, not the CHD.
#[tokio::test]
async fn test_in_folders_without_the_chds() {
    assert_round_trip("ZIP", "multiple", BIN_EXTENSION, &[]).await;
}

#[tokio::test]
async fn test_in_folders() {
    assert_round_trip("7Z", "always", BIN_EXTENSION, &[]).await;
}

#[tokio::test]
async fn test_no_check() {
    assert_round_trip("ZIP", "never", BIN_EXTENSION, &["--no-check"]).await;
}

/// `--recompress` changes nothing in either direction.
#[tokio::test]
async fn test_recompress() {
    // given
    let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    convert_all(&mut env, &["ZIP"]).await;

    // when, then
    convert_all(&mut env, &["CHD", "--recompress"]).await;
    assert!(system_directory.join("Game.chd").is_file());
    assert_all_complete(&mut env).await;

    // when, then
    convert_all(&mut env, &["ZIP", "--recompress"]).await;
    assert!(system_directory.join("Game.zip").is_file());
    assert_eq!(env.romfiles().await.len(), 1);
    assert_all_complete(&mut env).await;
}

/// Some tools put a set in a folder of its archive.
#[tokio::test]
async fn test_folder_in_archive() {
    // given
    let files = gdi_files("", BIN_EXTENSION, 1);
    let sets = [("Game", files.clone())];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    let before = contents(&system_directory);
    convert_all(&mut env, &["ZIP"]).await;
    let entries: Vec<(String, Vec<u8>)> = files
        .into_iter()
        .map(|(name, data)| (format!("Some folder/{name}"), data))
        .collect();
    let entries: Vec<(&str, &[u8])> = entries
        .iter()
        .map(|(name, data)| (&**name, &**data))
        .collect();
    let path = system_directory.join("Game.zip");
    write_zip(&path, &entries, zip::CompressionMethod::Stored);

    // when
    convert_all(&mut env, &["CHD"]).await;

    // then
    let paths = ["Game.chd", "IP.BIN", "disc.gdi"].map(|name| system_directory.join(name));
    assert!(contents(&system_directory).into_keys().eq(paths));
    convert_all(&mut env, &["ORIGINAL"]).await;
    assert_eq!(contents(&system_directory), before);
}

/// Two sets with files of the same names, in the same folder: only one can be loose.
#[tokio::test]
async fn test_colliding_names() {
    // given
    let sets = [("Game A", 1), ("Game B", 2)];
    let sets = sets.map(|(game, seed)| (game, gdi_files("", BIN_EXTENSION, seed)));
    let (mut env, system_directory) = loose_gdi_sets("multiple", &sets).await;
    convert_all(&mut env, &["ZIP"]).await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "never", system.id).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    let [zip_a, zip_b] = ["Game A.zip", "Game B.zip"].map(|name| system_directory.join(name));
    assert!(
        contents(&system_directory)
            .into_keys()
            .eq([&zip_a, &zip_b].map(Clone::clone))
    );
    let archive = std::fs::read(&zip_b).unwrap();

    // when
    let output = convert_all(&mut env, &["CHD"]).await;

    // then
    assert!(
        output.contains("disc.gdi\" already exists, skipping"),
        "{output}"
    );
    assert!(system_directory.join("Game A.chd").is_file());
    assert!(!zip_a.exists());
    assert_eq!(std::fs::read(&zip_b).unwrap(), archive);
    assert_all_complete(&mut env).await;

    // when
    convert_all(&mut env, &["ZIP"]).await;
    convert_all(&mut env, &["CHD", "--game-exact", "Game B"]).await;

    // then
    assert!(zip_a.is_file());
    assert!(system_directory.join("Game B.chd").is_file());
    assert!(!zip_b.exists());
    assert_all_complete(&mut env).await;
}

/// `sort-roms` gives each archive a folder of its own under `always` alone.
#[tokio::test]
async fn test_same_names_in_folders() {
    // given
    let sets = [("Game A", 1), ("Game B", 2)];
    let sets = sets.map(|(game, seed)| (game, gdi_files("", BIN_EXTENSION, seed)));
    let (mut env, system_directory) = loose_gdi_sets("multiple", &sets).await;
    convert_all(&mut env, &["ZIP"]).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert!(system_directory.join("Game A.zip").is_file());
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // when
    let output = convert_all(&mut env, &["CHD"]).await;

    // then
    assert!(!output.contains("skipping"), "{output}");
    for game in ["Game A", "Game B"] {
        let folder = system_directory.join(game);
        assert!(folder.join(format!("{game}.chd")).is_file());
        assert!(folder.join("IP.BIN").is_file());
        assert!(!folder.join(format!("{game}.zip")).exists());
    }
    assert_all_complete(&mut env).await;
}

/// A set that is all in `Trash` stays there.
#[tokio::test]
async fn test_trashed_game() {
    // given
    let sets = [("Game", gdi_files("", BIN_EXTENSION, 1))];
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    convert_all(&mut env, &["ZIP"]).await;
    trash_good_file(&mut env, &system_directory.join("Game.zip")).await;
    let trash = system_directory.join("Trash");

    // when
    convert_all(&mut env, &["CHD"]).await;

    // then
    let paths = ["Game.chd", "IP.BIN", "disc.gdi"].map(|name| trash.join(name));
    assert!(contents(&system_directory).into_keys().eq(paths));

    // when
    convert_all(&mut env, &["ZIP"]).await;

    // then
    assert!(
        contents(&system_directory)
            .into_keys()
            .eq([trash.join("Game.zip")])
    );
}
