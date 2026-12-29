use super::*;
use crate::test_support::TestEnv;

/// Runs `purge-roms --missing` and `check-roms` with the disk of the global
/// `ROM_DIRECTORY` away, its mount point `left` behind, empty, or gone too, then
/// checks that the library is whole once it is back.
async fn assert_library_kept(left: bool) {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    let rows = env.rows().await;
    let rom_directory = env.rom_directory.clone();
    let unmounted = env.tmp_directory.join("unmounted");
    std::fs::rename(&rom_directory, &unmounted).unwrap();
    if left {
        std::fs::create_dir(&rom_directory).unwrap();
    }

    // when
    env.run(&["purge-roms", "--missing"]).await.unwrap();
    env.run(&["check-roms", "--all"]).await.unwrap();

    // then
    assert_eq!(env.rows().await, rows);
    assert_eq!(get_rom_directory(&mut env.connection).await, rom_directory);
    if left {
        std::fs::remove_dir(&rom_directory).unwrap();
    }
    assert!(!rom_directory.exists());
    std::fs::rename(&unmounted, &rom_directory).unwrap();
    env.run(&["purge-roms", "--missing"]).await.unwrap();
    assert_eq!(env.rows().await, rows);
    assert!(env.romfile_path(&romfile).is_file());
}

#[tokio::test]
async fn test_gone() {
    assert_library_kept(false).await;
}

#[tokio::test]
async fn test_empty_mount_point() {
    assert_library_kept(true).await;
}

/// The file of a system given a directory of its own is under the global one until a
/// sort moves it, and is kept while that one is away.
#[tokio::test]
async fn test_file_left_in_the_global_directory() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let system_rom_directory = env.sibling_directory("own");
    std::fs::write(system_rom_directory.join("other"), b"other").unwrap();
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let rows = env.rows().await;
    std::fs::rename(&env.rom_directory, env.tmp_directory.join("unmounted")).unwrap();

    // when
    env.run(&["purge-roms", "--missing"]).await.unwrap();

    // then
    assert_eq!(env.rows().await, rows);
}
