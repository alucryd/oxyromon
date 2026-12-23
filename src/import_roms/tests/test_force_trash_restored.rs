use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a file in the trash, its ROM's row purged
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let fixture = "Test Game (USA, Europe).rom";
    let path = env.fixture(fixture).await;
    env.import_roms(&[&path]).await;
    let romfile = env.single_romfile().await;
    let duplicate = env.fixture(fixture).await;
    env.run(&["import-roms", "-t", duplicate.to_str().unwrap()])
        .await
        .unwrap();
    std::fs::remove_file(env.romfile_path(&romfile)).unwrap();
    env.run(&["purge-roms", "-m", "-y"]).await.unwrap();
    let system = env.system().await;
    assert!(env.roms_with_romfiles(&system).await.is_empty());

    // when the trash is imported
    let trash = env.rom_directory.join("Trash");
    env.run(&["import-roms", "-f", trash.to_str().unwrap()])
        .await
        .unwrap();

    // then the file is its game's again
    assert!(env.romfile_path(&romfile).is_file());
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 1);
    assert_eq!(
        std::fs::read_dir(trash.join("Duplicate")).unwrap().count(),
        0
    );
}

#[tokio::test]
async fn trashed_with_another_rom_in_it() {
    // given an imported file whose bytes are now another ROM's, trashed by
    // check-roms with its row
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let other = "Test Game (Japan).rom";
    std::fs::copy(
        env.fixture_source(other),
        system_directory.join("Test Game (USA, Europe).rom"),
    )
    .unwrap();
    env.run(&["check-roms", "-a"]).await.unwrap();
    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("Trash"), "{}", romfile.path);
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 1);
    let trashed = env.romfile_path(&romfile);

    // when the trash is imported
    env.run(&["import-roms", "-f", trashed.to_str().unwrap()])
        .await
        .unwrap();

    // then the file is the other ROM's
    assert!(system_directory.join(other).is_file());
    assert!(!trashed.exists());
    let roms = env.roms_with_romfiles(&system).await;
    assert!(roms.iter().any(|rom| rom.name == other));
}
