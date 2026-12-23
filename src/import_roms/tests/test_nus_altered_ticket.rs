use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given an imported title whose ticket was altered since, for the same title
    let mut env = TestEnv::with_dat("Test System (20261025) (CDN).dat").await;
    let title = env.fixture("Test Game (USA) (Update)").await;
    env.import_roms(&[&title]).await;
    let system = env.system().await;
    let ticket = env
        .system_directory(&system)
        .await
        .join("Test Game (USA) (Update)")
        .join("cetk.48");
    let mut bytes = std::fs::read(&ticket).unwrap();
    bytes[8] ^= 0xff;
    std::fs::write(&ticket, bytes).unwrap();
    let library = env.rom_directory.clone();

    // when the library is imported again, then the ticket is not taken for one
    // no DAT lists
    for flags in [&[][..], &["-f"], &["-f", "-t"], &["-f", "-d"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }
}
