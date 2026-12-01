use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    // when
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();

    // then
    let system = env.system().await;
    let romfile = env.single_romfile().await;
    assert!(romfile.path.ends_with(".zip"));
    assert_eq!(romfile.system_id, Some(system.id));
}
