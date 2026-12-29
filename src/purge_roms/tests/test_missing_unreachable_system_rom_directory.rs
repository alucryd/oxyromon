use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY outside the global one, its file
    // imported there, then the directory gone, as an unmounted disk is
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("NoIntro");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let before = env.single_romfile().await;
    std::fs::rename(
        &system_rom_directory,
        system_rom_directory.with_file_name("unmounted"),
    )
    .unwrap();

    // when
    purge_missing_romfiles(
        &mut env.connection,
        &env.progress_bar,
        &mut Purge::new(true, None),
    )
    .await
    .unwrap();

    // then: the row is kept
    assert_eq!(env.single_romfile().await.id, before.id);
}
