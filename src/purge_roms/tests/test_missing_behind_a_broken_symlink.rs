use super::*;
use crate::test_support::{RecordingTerm, TestEnv};
use std::os::unix::fs::symlink;

/// Two games' files are in `folder`, which is `link` or in it, a symlink to a disk
/// that is not there: the purge must keep their rows, and say so once, until an
/// empty folder takes the symlink's place.
async fn assert_rows_kept(link: &str, folder: &str) {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let folder = env.rom_directory.join(folder);
    let mut paths = vec![];
    for name in ["Test Game (Asia).rom", "Test Game (Japan).rom"] {
        let path = env.fixture(name).await;
        env.import_roms(&[&path]).await;
        paths.push(folder.join(name));
    }
    std::fs::create_dir_all(&folder).unwrap();
    for (romfile, new_path) in env.romfiles().await.iter().zip(&paths) {
        std::fs::rename(env.romfile_path(romfile), new_path).unwrap();
        let stored_path = env.stored_path(new_path);
        update_romfile(
            &mut env.connection,
            romfile.id,
            &stored_path,
            romfile.size as u64,
            romfile.system_id,
        )
        .await
        .unwrap();
    }
    let rows = env.rows().await;
    let link = env.rom_directory.join(link);
    let disk = env.tmp_directory.join("disk");
    let away = env.tmp_directory.join("away");
    std::fs::rename(&link, &away).unwrap();
    symlink(&disk, &link).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["purge-roms", "-m"]).await.unwrap();

    // then
    assert_eq!(env.rows().await, rows);
    assert!(link.is_symlink());
    let warning = format!(
        "\"{}\" is a symlink that leads to no directory",
        link.display()
    );
    assert_eq!(term.contents().matches(&warning).count(), 1);
    std::fs::rename(&away, &disk).unwrap();
    assert!(paths.iter().all(|path| path.is_file()));

    // when they are gone for good
    std::fs::remove_file(&link).unwrap();
    std::fs::create_dir(&link).unwrap();
    env.run(&["purge-roms", "-m"]).await.unwrap();

    // then
    assert!(env.romfiles().await.is_empty());
}

#[tokio::test]
async fn test_folder() {
    assert_rows_kept("Test System/Old", "Test System/Old").await;
}

#[tokio::test]
async fn test_trash() {
    assert_rows_kept("Test System/Trash", "Test System/Trash").await;
}

#[tokio::test]
async fn test_system_directory() {
    assert_rows_kept("Test System", "Test System").await;
}

#[tokio::test]
async fn test_trash_in_the_system_directory() {
    assert_rows_kept("Test System", "Test System/Trash").await;
}
