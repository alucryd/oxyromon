use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20241228) (MAME CHD).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    env.import_roms(&[&romfile_path]).await;

    let romfile = env.single_romfile().await;
    let original_path = env.romfile_path(&romfile);
    let mut data = tokio::fs::read(&original_path).await.unwrap();
    // flip a byte of hunk data: past the 124-byte header, and before the map,
    // which this fixture keeps at its end
    let index = data.len() * 3 / 4;
    data[index] ^= 0xFF;
    tokio::fs::write(&original_path, &data).await.unwrap();

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then
    assert!(!original_path.exists());
    let romfile = env.single_romfile().await;
    assert!(romfile.path.contains("/Trash/"));
    assert!(env.romfile_path(&romfile).is_file());
}
