use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a 3DS title's CIA as an ORE, back to its CDN folder, ticket and all
    let mut env = TestEnv::with_dat("Test System (20231024) (CIA).dat").await;
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    env.import_roms(&[&cia]).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let system = env.system().await;
    let folder = env
        .system_directory(&system)
        .await
        .join("Test Game (USA, Europe)");
    assert!(folder.join("cetk").is_file());

    // when the folder goes back to ORE
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

    // then its ticket goes with the rest, held by the ORE, and the folder too
    assert!(!folder.exists());
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    assert!(folder.join("cetk").is_file());
}
