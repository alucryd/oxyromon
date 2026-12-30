use super::*;

/// Of two sets whose tracks have the same names, with their sheets in the system's
/// directory, as older versions put them, one stays in its CHD until `sort-roms` gives
/// its sheet a folder of its own.
#[tokio::test]
async fn test() {
    // given
    let sets = [("Game A", 1), ("Game B", 2)].map(|(game, seed)| {
        let mut files = gdi_files("", BIN_EXTENSION, seed);
        files[0].0 = format!("{game}.gdi");
        files.retain(|(name, _)| name != "IP.BIN");
        (game, files)
    });
    let (mut env, system_directory) = loose_gdi_sets("never", &sets).await;
    let before = contents(&system_directory);
    convert_all(&mut env, &["CHD"]).await;
    env.move_out_of_folders().await;

    // when
    let output = convert_all(&mut env, &["ORIGINAL"]).await;

    // then
    assert!(
        output.contains("track01.bin\" already exists, skipping"),
        "{output}"
    );
    assert!(!system_directory.join("Game A.chd").exists());
    assert!(system_directory.join("Game B.chd").is_file());
    assert_all_complete(&mut env).await;

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    convert_all(&mut env, &["ORIGINAL"]).await;

    // then
    assert_eq!(contents(&system_directory), before);
    assert_all_complete(&mut env).await;
}
