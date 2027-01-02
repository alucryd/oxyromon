use super::library_folder_support::*;
use std::os::unix::fs::symlink;

/// The library's file is a symlink, to another disk for example: an export in its
/// folder and one in the folder it leads to.
#[tokio::test]
async fn test_file() {
    for is_target in [false, true] {
        // given
        let (mut env, library_path) = with_two_systems().await;
        let moved = env.tmp_directory.join("moved");
        std::fs::create_dir(&moved).unwrap();
        std::fs::rename(&library_path, moved.join("Game.iso")).unwrap();
        symlink(moved.join("Game.iso"), &library_path).unwrap();
        let directory = match is_target {
            true => &moved,
            false => library_path.parent().unwrap(),
        };

        assert_refused(&mut env, "ORIGINAL", directory).await;
    }
}

/// The folder of the library's file is a symlink: an export in the folder above it, and
/// one in the folder it leads to, where no name clashes.
#[tokio::test]
async fn test_folder() {
    for is_target in [false, true] {
        // given
        let (mut env, library_path) = with_arcade_game("Game", "Game/1.rom").await;
        let folder = library_path.parent().unwrap();
        let moved = env.tmp_directory.join("moved");
        std::fs::rename(folder, &moved).unwrap();
        symlink(&moved, folder).unwrap();
        let directory = match is_target {
            true => &moved,
            false => folder.parent().unwrap(),
        };

        assert_refused(&mut env, "ORIGINAL", directory).await;
    }
}
