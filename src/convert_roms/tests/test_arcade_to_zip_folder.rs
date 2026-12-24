use super::*;
use crate::test_support::dir_entry_names;
use std::collections::HashSet;

/// A library of loose arcade games, and the folder of one.
async fn loose_game() -> (TestEnv, PathBuf) {
    let (mut env, staged) = TestEnv::with_staged_arcade_games(false).await;
    env.import_roms(&[&staged]).await;
    let system = env.system().await;
    let folder = env.system_directory(&system).await.join("game");
    assert_eq!(dir_entry_names(&folder).len(), 2);
    (env, folder)
}

#[tokio::test]
async fn test_kept_with_unknown_files() {
    // given
    let (mut env, folder) = loose_game().await;
    let subfolder = folder.join("clone");
    std::fs::create_dir(&subfolder).unwrap();
    let unknown = [
        folder.join("notes.txt"),
        folder.join(".DS_Store"),
        subfolder.join("4.rom"),
    ];
    for path in &unknown {
        std::fs::write(path, b"not in the database").unwrap();
    }

    // when
    env.run(&["convert-roms", "-a", "-f", "ZIP"]).await.unwrap();

    // then
    assert!(folder.with_extension("zip").is_file());
    assert_eq!(
        dir_entry_names(&folder),
        HashSet::from(["notes.txt", ".DS_Store", "clone"].map(String::from))
    );
    for path in &unknown {
        assert!(path.is_file(), "{}", path.display());
    }
}

#[tokio::test]
async fn test_deleted_with_empty_subfolders() {
    // given
    let (mut env, folder) = loose_game().await;
    std::fs::create_dir_all(folder.join("empty").join("deeper")).unwrap();

    // when
    env.run(&["convert-roms", "-a", "-f", "ZIP"]).await.unwrap();

    // then
    assert!(folder.with_extension("zip").is_file());
    assert!(!folder.exists());
}
