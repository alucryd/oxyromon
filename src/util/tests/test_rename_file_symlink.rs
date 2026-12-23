use super::*;
use std::os::unix::fs::symlink;
use tempfile::TempDir;

/// A folder with a file, `file.rom`, and a symlink to it, `link.rom`.
fn setup() -> (TempDir, PathBuf, PathBuf) {
    let directory = TempDir::new().unwrap();
    let file = directory.path().join("file.rom");
    let link = directory.path().join("link.rom");
    std::fs::write(&file, b"content").unwrap();
    symlink(&file, &link).unwrap();
    (directory, file, link)
}

#[tokio::test]
async fn over_its_target() {
    // given
    let (_directory, file, link) = setup();

    // when
    rename_file(&ProgressBar::hidden(), &link, &file, false)
        .await
        .unwrap();

    // then
    assert!(!file.is_symlink());
    assert_eq!(std::fs::read(&file).unwrap(), b"content");
}

#[tokio::test]
async fn over_a_symlink_it_leads_through() {
    // given
    let (directory, _file, link) = setup();
    let first = directory.path().join("first.rom");
    symlink(&link, &first).unwrap();

    // when
    rename_file(&ProgressBar::hidden(), &first, &link, false)
        .await
        .unwrap();

    // then
    assert_eq!(std::fs::read(&link).unwrap(), b"content");
}

#[tokio::test]
async fn to_another_case_of_its_name() {
    // given
    let (directory, _file, link) = setup();

    // when
    let renamed = directory.path().join("LINK.rom");
    rename_file(&ProgressBar::hidden(), &link, &renamed, false)
        .await
        .unwrap();

    // then
    assert!(renamed.is_symlink());
    let mut names: Vec<_> = std::fs::read_dir(directory.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    assert_eq!(names, ["LINK.rom", "file.rom"]);
}
