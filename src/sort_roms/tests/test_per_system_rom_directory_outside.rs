use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY outside the global one
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();

    // then: stored relative to the system's directory
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.path, "Test System/1G1R/Test Game (USA, Europe).rom");
    assert!(system_rom_directory.join(&romfile.path).is_file());

    // Sorting back to the system root prunes the empty 1G1R subfolder.
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.path, "Test System/Test Game (USA, Europe).rom");
    assert!(system_rom_directory.join(&romfile.path).is_file());
    assert!(!system_rom_directory.join("Test System/1G1R").exists());
}
