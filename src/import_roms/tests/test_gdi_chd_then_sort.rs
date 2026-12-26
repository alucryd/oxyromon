use super::*;

#[tokio::test]
async fn test() {
    // given a GDI game's CHD, sheet and IP.BIN, in a system that keeps its games in subfolders
    let set = gdi_only_set(49);
    let mut roms = as_roms(&set);
    roms.push(("IP.BIN", b"boot".as_slice()));
    let mut env = library_with_files(
        &[("Game A", &roms)],
        &[("disc.gdi", &set[0].1), ("IP.BIN", b"boot")],
    )
    .await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    let dump = gdi_only_chd(&env, &set, "dump").await;
    import_with_output(&mut env, &["-u", "skip"], &dump).await;
    let system_directory = env.system_directory(&system).await;
    assert!(system_directory.join("Game A.chd").is_file());

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    let mut paths: Vec<String> = env
        .romfiles()
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    paths.sort();
    let mut expected = ["Game A.chd", "IP.BIN", "disc.gdi"]
        .map(|name| env.stored_path(&system_directory.join("Game A").join(name)));
    expected.sort();
    assert_eq!(paths, expected);
    assert_eq!(romfiles_on_disk(&mut env).await, 3);
}
