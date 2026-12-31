use super::*;

/// Two sets in the system's directory, as older versions put them, share a track: it
/// stays until both are converted.
#[tokio::test]
async fn test() {
    // given
    let mut sets = [("Game A", 1), ("Game B", 2)]
        .map(|(game, seed)| (game, gdi_files(game, BIN_EXTENSION, seed)));
    let warning = synthetic_bytes(16 * 2352, 3, 3);
    for (game, files) in &mut sets {
        let sheet = String::from_utf8(files[0].1.clone()).unwrap();
        files[0].1 = sheet
            .replace(&format!("{game} 2.raw"), "track02.raw")
            .into_bytes();
        files[3] = ("track02.raw".to_owned(), warning.clone());
    }
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    env.move_out_of_folders().await;
    let shared_path = system_directory.join("track02.raw");
    let before = contents(&system_directory);
    assert_eq!(before.len(), 9);

    // when
    env.run(&["convert-roms", "-a", "-f", "CHD", "--game-exact", "Game A"])
        .await
        .unwrap();

    // then
    assert!(system_directory.join("Game A.chd").is_file());
    assert_eq!(std::fs::read(&shared_path).unwrap(), warning);
    assert_all_complete(&mut env).await;

    // when the first set cannot have its track back
    let output = convert_all(&mut env, &["ORIGINAL"]).await;

    // then
    assert!(
        output.contains("track02.raw\" already exists, skipping"),
        "{output}"
    );
    assert!(system_directory.join("Game A.chd").is_file());
    assert_all_complete(&mut env).await;

    // when
    convert_all(&mut env, &["CHD"]).await;

    // then
    assert!(system_directory.join("Game B.chd").is_file());
    assert!(!shared_path.exists());
    assert_all_complete(&mut env).await;

    // when
    env.run(&[
        "convert-roms",
        "-a",
        "-f",
        "ORIGINAL",
        "--game-exact",
        "Game A",
    ])
    .await
    .unwrap();

    // then
    for (name, data) in &sets[0].1 {
        assert_eq!(&std::fs::read(system_directory.join(name)).unwrap(), data);
    }
    assert_all_complete(&mut env).await;
}
