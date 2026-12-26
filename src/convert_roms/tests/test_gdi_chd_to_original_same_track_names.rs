use super::*;

/// Of two sets whose tracks have the same names, in one directory, one stays in its
/// CHD until its sheet has a folder of its own.
#[tokio::test]
async fn test() {
    // given
    let sets = [("Game A", 1), ("Game B", 2)].map(|(game, seed)| {
        let mut files = gdi_files("", BIN_EXTENSION, seed);
        files[0].0 = format!("{game}.gdi");
        files.retain(|(name, _)| name != "IP.BIN");
        (game, files)
    });
    let (mut env, system_directory) = loose_gdi_sets("multiple", &sets).await;
    let before = contents(&system_directory);
    let system = env.system().await;
    convert_all(&mut env, &["CHD"]).await;
    env.set_string("GAME_SUBFOLDERS", "never", system.id).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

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
    env.set_string("GAME_SUBFOLDERS", "multiple", system.id)
        .await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    convert_all(&mut env, &["ORIGINAL"]).await;

    // then
    assert_eq!(contents(&system_directory), before);
    assert_all_complete(&mut env).await;
}
