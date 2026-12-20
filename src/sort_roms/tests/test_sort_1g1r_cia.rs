use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a CDN title imported from its CIA, one file for all its ROMs
    let mut env = TestEnv::with_dat("Test System (20231024) (CIA).dat").await;
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    env.import_roms(&[&cia]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    // when it is sorted into 1G1R
    env.add_to_list("REGIONS_ONE", "US", system.id).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then the CIA moves once, under its game's name, not into a title folder
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 1);
    let path = system_directory
        .join("1G1R")
        .join("Test Game (USA, Europe).cia");
    assert_eq!(romfiles[0].path, env.stored_path(&path));
    assert!(path.is_file());
    env.run(&["check-roms", "-a"]).await.unwrap();
}
