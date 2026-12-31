use super::*;
use crate::test_support::{TestEnv, dir_entry_names, write_zip};

/// A library whose "Game A" and "Game B" are the same GDI set, and that set.
async fn library_of_alike_games() -> (TestEnv, Vec<(&'static str, Vec<u8>)>) {
    let [set, _] = gdi_sets_sharing_files();
    let sets = [set.clone(), set];
    let env = library_of_gdi_sets(&sets).await;
    let [set, _] = sets;
    (env, set)
}

/// The game is the one named as the folder, else as the sheet, else the closest
/// to the folder's name when taking the first, else none.
#[tokio::test]
async fn test_choice() {
    for (mode, folder, sheet, game) in [
        ("skip", "dump", "disc.gdi", None),
        ("skip", "Game B", "disc.gdi", Some("Game B")),
        ("skip", "Game B", "Game A.gdi", Some("Game B")),
        ("skip", "dump", "Game B.gdi", Some("Game B")),
        ("first", "Game B dump", "disc.gdi", Some("Game B")),
        ("first", "Game A dump", "disc.gdi", Some("Game A")),
    ] {
        // given
        let (mut env, set) = library_of_alike_games().await;
        let mut files = set.clone();
        files[0].0 = sheet;
        let path = write_set(&env, &files, folder);

        // when
        let output = import_with_output(&mut env, &["-d", "-u", mode], &path).await;

        // then
        match game {
            Some(game) => {
                assert!(dir_entry_names(&path).is_empty(), "{output}");
                assert_set_in_library(&mut env, game, &set).await;
            }
            None => assert_eq!(dir_entry_names(&path).len(), 5, "{output}"),
        }
        let count = if game.is_some() { 5 } else { 0 };
        assert_eq!(env.romfiles().await.len(), count, "{output}");
    }
}

/// An archive that is extracted first tells the game by its name, as a folder does.
#[tokio::test]
async fn test_archive_name() {
    // given
    let (mut env, set) = library_of_alike_games().await;
    let entries: Vec<(&str, &[u8])> = set.iter().map(|(name, data)| (*name, &data[..])).collect();
    let path = env.tmp_directory.join("Game B.zip");
    write_zip(&path, &entries, zip::CompressionMethod::Stored);

    // when
    let output = import_with_output(&mut env, &["-x", "-u", "skip"], &path).await;

    // then
    assert!(output.contains("Processing \"Game B\""), "{output}");
    assert_set_in_library(&mut env, "Game B", &set).await;
    assert_eq!(env.romfiles().await.len(), 5);
}

/// An archive whose name is made of dots is not extracted beside other files.
#[tokio::test]
async fn test_archive_name_of_dots() {
    // given
    let (mut env, _) = library_of_alike_games().await;
    let other_path = env.tmp_directory.join("other.bin");
    std::fs::write(&other_path, "other").unwrap();
    let path = env.tmp_directory.join("...zip");
    let entries: &[(&str, &[u8])] = &[("readme.txt", b"readme")];
    write_zip(&path, entries, zip::CompressionMethod::Stored);

    // when
    let output = import_with_output(&mut env, &["-x", "-d"], &path).await;

    // then
    assert!(output.contains("readme.txt"), "{output}");
    assert!(other_path.is_file(), "{output}");
}

/// Of two games imported without a track, neither gets it from a folder that is
/// not named after one of them. The only one to lack it does, and once both have
/// it the folder's files are present.
#[tokio::test]
async fn test_missing_track() {
    // given
    let (mut env, set) = library_of_alike_games().await;
    let (track, files) = set.split_last().unwrap();
    for name in ["Game A", "Game B"] {
        let path = write_set(&env, files, name);
        import_with_output(&mut env, &["-u", "skip"], &path).await;
    }
    let path = write_set(&env, &set, "dump");

    // when
    import_with_output(&mut env, &["-d", "-u", "first"], &path).await;

    // then
    assert_eq!(dir_entry_names(&path).len(), 5);
    assert_eq!(env.romfiles().await.len(), 8);

    // when
    let named_path = write_set(&env, std::slice::from_ref(track), "Game A");
    write_set(&env, &set[..1], "Game A");
    import_with_output(&mut env, &["-u", "skip"], &named_path).await;
    import_with_output(&mut env, &["-u", "skip"], &path).await;

    // then
    for game in ["Game A", "Game B"] {
        assert_set_in_library(&mut env, game, &set).await;
    }
    assert_eq!(dir_entry_names(&path).len(), 4);

    // when
    let output = import_with_output(&mut env, &["-d", "-u", "skip"], &path).await;

    // then
    assert_eq!(dir_entry_names(&path).len(), 4);
    assert!(!output.contains("Multiple matches"), "{output}");
}

/// The files of a set right in the system's directory, as `GAME_SUBFOLDERS` had
/// them, stay those of their game: a file added there is not the other's.
#[tokio::test]
async fn test_sheet_in_library() {
    // given
    let (mut env, set) = library_of_alike_games().await;
    let (track, files) = set.split_last().unwrap();
    let path = write_set(&env, files, "Game B");
    import_with_output(&mut env, &["-u", "skip"], &path).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    for romfile in env.romfiles().await {
        let path = env.romfile_path(&romfile);
        let flat_path = system_directory.join(path.file_name().unwrap());
        std::fs::rename(&path, &flat_path).unwrap();
        let stored = env.stored_path(&flat_path);
        let size = romfile.size as u64;
        update_romfile(
            &mut env.connection,
            romfile.id,
            &stored,
            size,
            Some(system.id),
        )
        .await
        .unwrap();
    }
    std::fs::write(system_directory.join(track.0), &track.1).unwrap();

    // when
    import_with_output(&mut env, &["-u", "skip"], &system_directory).await;

    // then
    let place = system_directory.join("Game B").join(track.0);
    assert!(place.is_file());
    assert_eq!(env.romfiles().await.len(), 5);
}
