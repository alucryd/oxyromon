use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a CIA whose content no DAT lists, and whose TMD the library lacks
    let mut env = TestEnv::new().await;
    env.import_dat_replacing(
        "Test System (20231024) (CIA).dat",
        &[("size=\"1163264\"", "size=\"1\"")],
    )
    .await;
    let cia_path = env.fixture("Test Game (USA, Europe).cia").await;

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        "-d",
        cia_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the TMD, matched last, does not make up for the content
    assert!(!cia_path.exists());
    assert!(env.romfiles().await.is_empty());
}
