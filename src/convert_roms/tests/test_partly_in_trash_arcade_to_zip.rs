use super::*;
use crate::test_support::logiqx_dat;
use std::collections::HashSet;

/// Archives an arcade game with a good file, `trashed`, in `Trash`, where
/// another game has one too.
async fn assert_trash_kept(trashed: &str) {
    // given
    let games: [GameRoms<'_>; 2] = [
        (
            "alpha",
            &[("1.rom", b"alpha's first"), ("2.rom", b"alpha's second")],
        ),
        (
            "beta",
            &[("3.rom", b"beta's first"), ("4.rom", b"beta's second")],
        ),
    ];
    let mut env = TestEnv::new().await;
    let dat_path = env.tmp_directory.join("arcade.dat");
    std::fs::write(&dat_path, logiqx_dat("Arcade", &games)).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    for (name, data) in games.iter().flat_map(|(_, roms)| *roms) {
        let path = env.tmp_directory.join(name);
        std::fs::write(&path, data).unwrap();
        env.import_roms(&[&path]).await;
    }
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let folder = system_directory.join("alpha");
    trash_good_file(&mut env, &folder.join(trashed)).await;
    trash_good_file(&mut env, &system_directory.join("beta").join("3.rom")).await;
    std::fs::write(folder.join("notes.txt"), b"a file of the user's").unwrap();

    // when
    env.run(&["convert-roms", "-a", "-g", "alpha", "-f", "ZIP"])
        .await
        .unwrap();

    // then
    assert_eq!(
        dir_entry_names(&system_directory.join("Trash")),
        HashSet::from(["3.rom".to_string()])
    );
    assert_eq!(
        dir_entry_names(&folder),
        HashSet::from(["notes.txt".to_string()])
    );
    let archive_path = system_directory.join("alpha.zip");
    assert_archive_outlives_purge(&mut env, &archive_path, 2).await;
}

#[tokio::test]
async fn test_first_file() {
    assert_trash_kept("1.rom").await;
}

#[tokio::test]
async fn test_last_file() {
    assert_trash_kept("2.rom").await;
}
