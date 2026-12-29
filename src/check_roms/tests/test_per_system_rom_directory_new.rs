use crate::test_support::TestEnv;

/// A system's files are checked under the global directory when its own is new,
/// and empty until a sort moves them there.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    env.corrupt(&env.romfile_path(&romfile)).await;
    let system_rom_directory = env.sibling_directory("new");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then
    assert!(env.single_romfile().await.path.contains("/Trash/"));
}
