use super::*;
use crate::test_support::{TestEnv, synthetic_bytes};

/// Imports with `flag` a GDI set's ZIP, one of whose tracks was skipped because another file had
/// its place, once more after that file is gone: checks that the game gets the track. The ZIP is
/// `flag`'s only when the game has all its files.
async fn assert_track_imported(flag: &str) {
    // given
    let mut env = TestEnv::new().await;
    let (path, folder, zip_path, _) =
        import_gdi_zip_onto(&mut env, &[flag], |_| synthetic_bytes(500, 5, 1)).await;
    std::fs::remove_file(&path).unwrap();
    let args = [
        "import-roms",
        "-u",
        "skip",
        flag,
        zip_path.to_str().unwrap(),
    ];

    // when
    env.run(&args).await.unwrap();

    // then
    let game_directory = path.parent().unwrap();
    assert_eq!(file_names(game_directory), file_names(&folder));
    for name in file_names(&folder) {
        assert!(
            std::fs::read(game_directory.join(&name)).unwrap()
                == std::fs::read(folder.join(&name)).unwrap(),
            "{name}"
        );
    }
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 5);
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, 2);
    assert!(zip_path.is_file());

    // when
    env.run(&args).await.unwrap();

    // then
    assert!(!zip_path.exists());
    assert_eq!(file_names(game_directory), file_names(&folder));
}

#[tokio::test]
async fn test_trash() {
    assert_track_imported("-t").await;
}

#[tokio::test]
async fn test_delete() {
    assert_track_imported("-d").await;
}
