use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20241228) (MAME CHD).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    env.import_roms(&[&romfile_path]).await;

    let romfile = env.single_romfile().await;
    let original_path = env.romfile_path(&romfile);
    let other_chd = env.fixture_source("Test Game (USA, Europe) (ISO).chd");
    tokio::fs::copy(&other_chd, &original_path).await.unwrap();

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then
    assert!(!original_path.exists());
    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("/Trash/"));
    assert!(env.romfile_path(&romfile).is_file());
}
