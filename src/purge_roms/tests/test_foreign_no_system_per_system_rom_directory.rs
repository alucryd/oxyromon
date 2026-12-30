use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: a row with no system, stored relative to a system's
    // ROM_DIRECTORY inside the global one, as import wrote it before the
    // upgrade, and a file no row names in the global one
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.rom_directory.join("NoIntro");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    update_romfile(
        &mut env.connection,
        romfile.id,
        &romfile.path,
        u64::try_from(romfile.size).unwrap(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(env.single_romfile().await.system_id, None);
    let path = system_rom_directory.join(&romfile.path);
    assert!(path.is_file());
    let foreign_path = env
        .fixture_into(&env.rom_directory, "Test Game (Asia).rom")
        .await;

    // when
    purge_foreign_romfiles(
        &mut env.connection,
        &env.progress_bar,
        &mut Purge::new(true, None),
    )
    .await
    .unwrap();

    // then: the row's file is kept, and the foreign file deleted
    assert!(path.is_file());
    assert!(!foreign_path.exists());
}
