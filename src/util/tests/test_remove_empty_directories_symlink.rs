use super::*;
use std::fs::Permissions;
use std::os::unix::fs::{PermissionsExt, symlink};

/// A kept directory with `link` in it, a symlink to the directory `target`.
fn setup() -> (TempDir, PathBuf, PathBuf, HashSet<PathBuf>) {
    let root = TempDir::new().unwrap();
    let kept = root.path().join("kept");
    let target = root.path().join("target");
    let link = kept.join("link");
    std::fs::create_dir(&kept).unwrap();
    std::fs::create_dir(&target).unwrap();
    symlink(&target, &link).unwrap();
    (root, link, target, HashSet::from([kept]))
}

#[tokio::test]
async fn to_a_directory_with_a_file() {
    // given
    let (_root, link, target, kept_directories) = setup();
    std::fs::write(target.join("other.rom"), b"other").unwrap();

    // when
    remove_empty_directories(&link, &kept_directories)
        .await
        .unwrap();

    // then
    assert!(link.join("other.rom").is_file());
}

/// As when the disk it is on is not there.
#[tokio::test]
async fn to_a_missing_directory() {
    // given
    let (_root, link, target, kept_directories) = setup();
    std::fs::remove_dir(&target).unwrap();

    // when
    remove_empty_directories(&link, &kept_directories)
        .await
        .unwrap();

    // then
    assert!(link.is_symlink());
}

#[tokio::test]
async fn to_an_empty_directory() {
    // given
    let (_root, link, target, kept_directories) = setup();

    // when
    remove_empty_directories(&link, &kept_directories)
        .await
        .unwrap();

    // then
    assert!(link.is_symlink());
    assert!(target.is_dir());
}

/// One that cannot be listed, one that cannot be entered, and one that is both.
#[tokio::test]
async fn to_a_closed_directory() {
    for mode in [0o300, 0o600, 0o000] {
        // given
        let (_root, link, target, kept_directories) = setup();
        std::fs::write(target.join("other.rom"), b"other").unwrap();
        std::fs::set_permissions(&target, Permissions::from_mode(mode)).unwrap();

        // when
        let result = remove_empty_directories(&link, &kept_directories).await;

        // then
        std::fs::set_permissions(&target, Permissions::from_mode(0o700)).unwrap();
        result.unwrap();
        assert!(link.join("other.rom").is_file());
    }
}

/// The folder above the target cannot be entered, so nothing tells whether it is there.
#[tokio::test]
async fn to_a_directory_in_a_closed_one() {
    // given
    let (root, link, target, kept_directories) = setup();
    let closed = root.path().join("closed");
    std::fs::create_dir(&closed).unwrap();
    std::fs::rename(&target, closed.join("target")).unwrap();
    std::fs::remove_file(&link).unwrap();
    symlink(closed.join("target"), &link).unwrap();
    std::fs::set_permissions(&closed, Permissions::from_mode(0o000)).unwrap();

    // when
    let result = remove_empty_directories(&link, &kept_directories).await;

    // then
    std::fs::set_permissions(&closed, Permissions::from_mode(0o700)).unwrap();
    result.unwrap();
    assert!(link.is_symlink());
    assert!(link.is_dir());
}
