use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a system whose ROM_DIRECTORY, outside the global one, is gone,
    // as an unmounted disk is
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let before = env.single_romfile().await;
    let unmounted = env.sibling_directory("unmounted");
    std::fs::remove_dir(&unmounted).unwrap();
    std::fs::rename(&system_rom_directory, &unmounted).unwrap();

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then its romfile is left alone, not judged missing and trashed
    let after = env.single_romfile().await;
    assert_eq!(after.path, before.path);
    std::fs::rename(&unmounted, &system_rom_directory).unwrap();
    assert!(system_rom_directory.join(&after.path).is_file());
}

/// A file left under the global directory does not make up for the one in the system's,
/// gone or with its mount point `left` behind, empty.
async fn assert_skipped_with_a_file_left(left: bool) {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let left_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&left_path]).await;
    let left_romfile = env.single_romfile().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let away_path = env.fixture("Test Game (Japan).rom").await;
    env.import_roms(&[&away_path]).await;
    let rows = env.rows().await;
    assert_eq!(rows.0.len(), 2);
    let unmounted = env.tmp_directory.join("unmounted");
    std::fs::rename(&system_rom_directory, &unmounted).unwrap();
    if left {
        std::fs::create_dir(&system_rom_directory).unwrap();
    }
    env.corrupt(&env.rom_directory.join(&left_romfile.path))
        .await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then
    assert_eq!(env.rows().await, rows);
}

#[tokio::test]
async fn test_file_left_in_the_global_directory() {
    assert_skipped_with_a_file_left(false).await;
}

#[tokio::test]
async fn test_empty_mount_point() {
    assert_skipped_with_a_file_left(true).await;
}
