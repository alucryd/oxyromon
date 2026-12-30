use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY inside the global one, its file where
    // import put it
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.rom_directory.join("NoIntro");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    // when
    purge_missing_romfiles(
        &mut env.connection,
        &env.progress_bar,
        &mut Purge::new(true, None),
    )
    .await
    .unwrap();

    // then: the row is kept, and so is its file
    let romfile = env.single_romfile().await;
    assert!(system_rom_directory.join(&romfile.path).is_file());
}
