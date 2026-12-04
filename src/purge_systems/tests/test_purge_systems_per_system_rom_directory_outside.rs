use super::*;
use crate::test_support::TestEnv;
use std::path::Path;
use walkdir::WalkDir;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY outside the global one, a romfile
    // linked to its game, and one trashed earlier whose game is gone
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    for fixture in ["Test Game (Japan).rom", "Test Game (USA, Europe).rom"] {
        let romfile_path = env.fixture(fixture).await;
        env.import_roms(&[&romfile_path]).await;
    }
    env.run(&["sort-roms", "-a", "-y", "-o", "JP"])
        .await
        .unwrap();
    delete_game_by_name_and_system_id(&mut env.connection, "Test Game (USA, Europe)", system.id)
        .await;
    let trashed = find_romfiles_in_trash(&mut env.connection).await;
    assert_eq!(trashed.len(), 1);
    assert!(trashed[0].path.starts_with("Test System/Trash/"));
    assert_eq!(trashed[0].system_id, Some(system.id));
    assert_eq!(env.romfiles().await.len(), 2);

    // when
    purge_system(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();

    // then: every row is detached, its path absolute, its
    // file in the system's trash
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);
    let mut paths = vec![];
    for romfile in romfiles {
        assert_eq!(romfile.system_id, None);
        let path = Path::new(&romfile.path).to_path_buf();
        assert!(path.is_absolute(), "{}", romfile.path);
        assert!(
            path.starts_with(system_rom_directory.join("Test System/Trash")),
            "{}",
            romfile.path
        );
        assert!(path.is_file());
        paths.push(path);
    }

    // when
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

    // then: the rows are gone, and their files from the system's trash
    assert!(env.romfiles().await.is_empty());
    for path in &paths {
        assert!(!path.exists());
    }
    let trashed_files = WalkDir::new(system_rom_directory.join("Test System/Trash"))
        .into_iter()
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.file_type().is_file())
        .count();
    assert_eq!(trashed_files, 0);
}
