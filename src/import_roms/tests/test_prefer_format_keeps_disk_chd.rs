use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let (mut env, staged) = TestEnv::with_staged_arcade_games(true).await;
    let chd = std::fs::read(staged.join("hdd.chd")).unwrap();
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "ZIP", system.id).await;

    // when
    env.import_roms(&[&staged]).await;

    // then
    let system_directory = env.system_directory(&system).await;
    assert!(system_directory.join("game.zip").is_file());
    let chd_path = system_directory.join("game").join("hdd.chd");
    assert!(std::fs::read(chd_path).is_ok_and(|data| data == chd));
    for romfile in env.romfiles().await {
        assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
    }
}
