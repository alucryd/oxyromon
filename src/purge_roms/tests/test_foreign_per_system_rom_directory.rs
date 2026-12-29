use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: a system-relative, a global-relative and an unmoved row, the system's ROM_DIRECTORY
    // inside the global one, and a file no row names in the global one
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let rows = env.legacy_rows("NoIntro").await;
    let romfile_paths = [
        rows.system_rom_directory.join(&rows.system_relative.path),
        env.rom_directory.join(&rows.global_relative.path),
        env.rom_directory.join(&rows.unmoved.path),
    ];
    for romfile_path in &romfile_paths {
        assert!(romfile_path.is_file());
    }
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

    // then: the foreign file is deleted, and every row's file kept
    assert!(!foreign_path.exists());
    for romfile_path in &romfile_paths {
        assert!(
            romfile_path.is_file(),
            "\"{}\" was deleted",
            romfile_path.display()
        );
    }
}
