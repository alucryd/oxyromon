use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY outside the global one, and a romfile
    // whose game is gone
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let path = system_rom_directory.join(env.single_romfile().await.path);
    assert!(path.is_file());

    delete_game_by_name_and_system_id(&mut env.connection, "Test Game (USA, Europe)", system.id)
        .await;

    // when
    let romfiles = find_orphan_romfiles(&mut env.connection).await;
    purge_romfiles(
        &mut env.connection,
        &env.progress_bar,
        &mut Purge::new(true, None),
        "orphan",
        romfiles,
    )
    .await
    .unwrap();

    // then: its file under the system's directory is deleted with its row
    assert!(!path.exists());
    assert!(env.romfiles().await.is_empty());
}
