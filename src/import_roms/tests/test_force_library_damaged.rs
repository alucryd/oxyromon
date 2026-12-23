use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given an imported file damaged since, and another cut short
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let first = env.fixture("Test Game (USA, Europe).rom").await;
    let second = env.fixture("Test Game (Japan).rom").await;
    env.import_roms(&[&first, &second]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    env.corrupt(&system_directory.join("Test Game (USA, Europe).rom"))
        .await;
    env.truncate(&system_directory.join("Test Game (Japan).rom"), 100)
        .await;
    let library = env.rom_directory.clone();

    // when the library is imported again, then both are left for check-roms
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}

#[tokio::test]
async fn name_in_another_case() {
    // given a damaged file whose name is in another case than its row's
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let rom = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let path = system_directory.join("Test Game (USA, Europe).rom");
    std::fs::rename(&path, system_directory.join("test game (usa, europe).rom")).unwrap();
    if !path.exists() {
        // two files to a file system that minds case
        return;
    }
    env.corrupt(&path).await;
    let library = env.rom_directory.clone();

    // when, then
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}
