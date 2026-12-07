use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a romfile stored relative to its system's directory, outside the
    // global one, and a different untracked file at the same relative path in
    // the global directory
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let before = env.single_romfile().await;
    let other_path = env.rom_directory.join(&before.path);
    tokio::fs::create_dir_all(other_path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::copy(env.fixture_source("Test Game (Japan).rom"), &other_path)
        .await
        .unwrap();

    // when the untracked global file is imported with -s <system>
    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        other_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then it is imported rather than skipped as already in the database
    assert_eq!(env.romfiles().await.len(), 2);
}
