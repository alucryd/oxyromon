use super::*;

/// The archive goes to the place of the first of its games, and the run stops at the
/// second: its patch has left the trash by then, as `purge-roms --trash` would delete it.
#[tokio::test]
async fn test() {
    // given an archive in the trash that holds two games, the second with a patch
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        ("Alpha (USA)", &[("a.rom", b"a")]),
        ("Beta (Europe)", &[("b.rom", b"b")]),
    ];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    store_archive(
        &mut env,
        "Trash/both.zip",
        &[("a.rom", b"a"), ("b.rom", b"b")],
    )
    .await;
    store_patch(&mut env, "Trash/both.ips", "b.rom").await;

    // when both are wanted
    let error = env
        .run(&["sort-roms", "-a", "-y", "-o", "US", "-r", "EU"])
        .await
        .unwrap_err();

    // then
    let error = error.to_string();
    assert!(error.contains("has already moved it"), "{error}");
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let files = snapshot(&directory)
        .into_iter()
        .filter(|(path, ..)| path.is_file())
        .map(|(path, ..)| path.strip_prefix(&directory).unwrap().to_owned())
        .collect_vec();
    assert_eq!(
        files,
        ["1G1R/Alpha (USA).zip", "Beta (Europe).ips"].map(PathBuf::from)
    );
}
