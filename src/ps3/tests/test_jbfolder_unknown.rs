use super::*;

/// A folder of no game the system lists is left as it is.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let (disc, _) = setup(&mut env).await;
    let jb = env.tmp_directory.join(GAME);
    disc.write_jb(&jb);
    std::fs::write(jb.join("PS3_DISC.SFB"), "another game").unwrap();

    // when
    env.run(&[
        "import-roms",
        "-s",
        "Sony - PlayStation 3",
        "-u",
        "skip",
        jb.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert!(env.romfiles().await.is_empty());
    assert!(jb.join("PS3_GAME/USRDIR/EBOOT.BIN").is_file());
}
