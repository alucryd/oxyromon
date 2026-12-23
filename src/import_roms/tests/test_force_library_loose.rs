use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two games imported as loose files
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let first = env.fixture("Test Game (USA, Europe).rom").await;
    let second = env.fixture("Test Game (Japan).rom").await;
    env.import_roms(&[&first, &second]).await;
    let library = env.rom_directory.clone();

    // when the library is imported again, then its files stay
    for flags in [&["-f"][..], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}
