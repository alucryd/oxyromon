use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY outside the global one, and a row
    // written before the system had it, its file still in the global one
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    let global_path = env.rom_directory.join(&romfile.path);
    tokio::fs::create_dir_all(global_path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::rename(system_rom_directory.join(&romfile.path), &global_path)
        .await
        .unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then: the file moves into the system's directory, and the global
    // directory it leaves empty is kept
    let romfile = env.single_romfile().await;
    assert!(system_rom_directory.join(&romfile.path).is_file());
    assert!(!global_path.exists());
    assert!(env.rom_directory.is_dir());
}
