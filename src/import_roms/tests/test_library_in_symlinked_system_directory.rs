use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a system whose folder is a symlink to a directory elsewhere, and
    // a ROM imported there
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let elsewhere = env.sibling_directory("elsewhere");
    std::os::unix::fs::symlink(&elsewhere, &system_directory).unwrap();
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;
    assert!(elsewhere.join("Test Game (USA, Europe).rom").is_file());

    // when that directory is imported, with or without -f, then the file stays
    for flags in [&["-t"][..], &["-d"], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &elsewhere).await;
        assert!(
            elsewhere.join("Test Game (USA, Europe).rom").is_file(),
            "{flags:?}"
        );
    }
}
