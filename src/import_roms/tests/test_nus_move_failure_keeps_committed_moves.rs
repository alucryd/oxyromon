use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a title's folder, and a non-empty directory where one of its
    // files should land, which no rename can replace, root's included
    let mut env = TestEnv::with_dat("Test System (20261025) (CDN).dat").await;
    let nus_directory = env.tmp_directory.join("Test Game (USA) (Update)");
    std::fs::create_dir(&nus_directory).unwrap();
    for entry in std::fs::read_dir(env.fixture_source("Test Game (USA) (Update)")).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, nus_directory.join(path.file_name().unwrap())).unwrap();
    }

    let system = env.system().await;
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let game_directory = system_directory.join("Test Game (USA) (Update)");
    let blocker = game_directory.join("00000012.h3");
    std::fs::create_dir_all(blocker.join("taken")).unwrap();

    // when importing it, the blocked file fails to move
    let import_dir = env.tmp_directory.clone();
    let _ = env
        .run(&["import-roms", import_dir.to_str().unwrap()])
        .await;

    // then the files moved before the failure kept their rows: each was
    // committed the moment it landed (#471)
    let romfiles = find_romfiles(&mut env.connection).await;
    let moved: Vec<_> = std::fs::read_dir(&game_directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    assert!(!moved.is_empty(), "nothing moved before the failure");
    for path in &moved {
        let relative = path
            .strip_prefix(&env.rom_directory)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(
            romfiles.iter().any(|romfile| romfile.path == relative),
            "{} moved without its row",
            path.display()
        );
    }

    // and every row points at a file that is there
    for romfile in &romfiles {
        assert!(
            env.rom_directory.join(&romfile.path).is_file(),
            "{} has no file",
            romfile.path
        );
    }
    assert!(blocker.is_dir());

    // and the game is no longer wanted: its completion counts what came in,
    // though the import as a whole failed
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, 1);
}
