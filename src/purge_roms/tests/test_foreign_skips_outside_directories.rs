use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY outside the global one, and a file no
    // row names in each
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let outside_path = env
        .fixture_into(&system_rom_directory, "Test Game (Asia).rom")
        .await;
    let inside_path = env
        .fixture_into(&env.rom_directory, "Test Game (Japan).rom")
        .await;

    // when
    purge_foreign_romfiles(
        &mut env.connection,
        &env.progress_bar,
        &mut Purge::new(true, None),
    )
    .await
    .unwrap();

    // then: only the global directory is swept
    assert!(!inside_path.exists());
    assert!(outside_path.is_file());
}
