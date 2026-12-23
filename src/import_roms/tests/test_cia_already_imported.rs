use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a CIA imported, and a second copy of it
    let mut env = TestEnv::with_dat("Test System (20231024) (CIA).dat").await;
    let first = env.fixture("Test Game (USA, Europe).cia").await;
    env.import_roms(&[&first]).await;
    let second = env.fixture("Test Game (USA, Europe).cia").await;
    let system = env.system().await;

    // when the copy is imported, to be deleted as a duplicate
    import_cia(
        &mut env.connection,
        &env.progress_bar,
        &Some(&system),
        &HashSet::new(),
        CommonRomfile::from_path(&second).unwrap(),
        false,
        true,
        UnattendedMode::Skip,
        false,
    )
    .await
    .unwrap();

    // then every file of it is a duplicate: the copy is deleted, the first kept
    assert!(!second.exists());
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);
    assert!(env.rom_directory.join(&romfiles[0].path).is_file());
}
