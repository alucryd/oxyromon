use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20210402) (Headered).dat").await;

    let romfile_path = env.fixture("Test Game (USA, Europe) (Headered).rom").await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    env.set_string("PREFER_FORMAT", "ZIP", system.id).await;

    // when, a ROM behind a header only matching its system's DAT
    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        romfile_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    let romfile = env.single_romfile().await;
    assert_eq!(
        romfile.path,
        env.stored_path(&system_directory.join("Test Game (USA, Europe).zip")),
    );
    assert!(env.romfile_path(&romfile).is_file());
}
