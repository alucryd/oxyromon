use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given an imported file that is now empty
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;
    let romfile = env.single_romfile().await;
    env.truncate(&env.romfile_path(&romfile), 0).await;
    let library = env.rom_directory.clone();

    // when the library is imported again, then it is left for check-roms
    for flags in [&[][..], &["-f"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }

    // and an empty file no ROM uses is still deleted
    let empty_path = env.tmp_directory.join("empty.rom");
    std::fs::write(&empty_path, b"").unwrap();
    env.import_roms(&[&empty_path]).await;
    assert!(!empty_path.exists());
}
