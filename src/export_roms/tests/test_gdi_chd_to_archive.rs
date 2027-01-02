use super::*;
use crate::test_support::{SyntheticGdiGame, dir_entry_names};

/// Checks that the archive at `path` has the files of `game` and no other.
async fn assert_archive(
    env: &mut crate::test_support::TestEnv,
    path: &Path,
    game: &SyntheticGdiGame,
) {
    let folder = create_tmp_directory(&mut env.connection).await.unwrap();
    let archive = CommonRomfile::from_path(&path).unwrap();
    let files = archive.as_archive(&env.progress_bar, None).await.unwrap();
    assert_eq!(files.len(), game.file_hashes.len());
    for file in files {
        file.to_common(&env.progress_bar, &folder.path())
            .await
            .unwrap();
    }
    assert_gdi_folder_without(folder.path(), game, &[]);
}

/// An archive of an earlier export is replaced, and not added to.
#[tokio::test]
async fn test() {
    for format in ["ZIP", "7Z"] {
        // given
        let (mut env, set) = gdi_sets("CHD").await;
        let destination = new_destination(&env, "export");

        for _ in 0..2 {
            // when
            export_gdi_games(&mut env, &[format], &destination).await;

            // then
            let names =
                ["Game A", "Game B"].map(|name| format!("{name}.{}", format.to_lowercase()));
            assert_eq!(dir_entry_names(&destination), names.clone().into());
            for (game, name) in set.games.iter().zip(names) {
                assert_archive(&mut env, &destination.join(name), game).await;
            }
        }
    }
}
