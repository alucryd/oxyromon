use super::*;
use tempfile::TempDir;

/// A folder with a file, `source.rom`, and where it is copied, `copy.rom`.
fn setup() -> (TempDir, PathBuf, PathBuf) {
    let directory = TempDir::new().unwrap();
    let source = directory.path().join("source.rom");
    let copy = directory.path().join("copy.rom");
    std::fs::write(&source, b"content").unwrap();
    (directory, source, copy)
}

async fn copy(source: &Path, destination: &Path) -> Result<()> {
    copy_file(&ProgressBar::hidden(), &source, &destination, false).await
}

/// Neither file changes with the other, and nothing else is left in the folder.
fn assert_copied(directory: &TempDir, source: &Path, copy: &Path) {
    assert_eq!(std::fs::read(source).unwrap(), b"content");
    assert_eq!(std::fs::read(copy).unwrap(), b"content");
    std::fs::write(copy, b"changed").unwrap();
    assert_eq!(std::fs::read(source).unwrap(), b"content");
    assert_eq!(
        crate::test_support::dir_entry_names(directory.path()),
        HashSet::from(["source.rom".to_string(), "copy.rom".to_string()])
    );
}

#[tokio::test]
async fn over_a_hard_link_to_its_source() {
    // given
    let (directory, source, destination) = setup();
    std::fs::hard_link(&source, &destination).unwrap();

    // when
    copy(&source, &destination).await.unwrap();

    // then
    assert_copied(&directory, &source, &destination);
}

#[tokio::test]
async fn over_a_hard_link_to_another_file() {
    // given
    let (_directory, source, destination) = setup();
    let other_directory = TempDir::new().unwrap();
    let other = other_directory.path().join("other.rom");
    std::fs::write(&other, b"other").unwrap();
    std::fs::hard_link(&other, &destination).unwrap();

    // when
    copy(&source, &destination).await.unwrap();

    // then
    assert_eq!(std::fs::read(&destination).unwrap(), b"content");
    assert_eq!(std::fs::read(&other).unwrap(), b"other");
}

#[cfg(unix)]
#[tokio::test]
async fn over_a_symlink_to_its_source() {
    // given
    let (directory, source, destination) = setup();
    std::os::unix::fs::symlink(&source, &destination).unwrap();

    // when
    copy(&source, &destination).await.unwrap();

    // then
    assert!(!destination.is_symlink());
    assert_copied(&directory, &source, &destination);
}

#[cfg(unix)]
#[tokio::test]
async fn onto_itself_through_a_symlinked_folder() {
    use std::os::unix::fs::MetadataExt;

    // given
    let (directory, source, _) = setup();
    let other_directory = TempDir::new().unwrap();
    let link = other_directory.path().join("link");
    std::os::unix::fs::symlink(directory.path(), &link).unwrap();
    let inode = source.metadata().unwrap().ino();

    // when
    copy(&source, &link.join("source.rom")).await.unwrap();

    // then
    assert_eq!(std::fs::read(&source).unwrap(), b"content");
    assert_eq!(source.metadata().unwrap().ino(), inode);
}

/// What a full disk or a source that cannot be read to its end leaves.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn that_fails_keeps_the_earlier_copy() {
    // given
    let (directory, source, destination) = setup();
    copy(&source, &destination).await.unwrap();

    // when: its first byte is at an address that is never mapped
    copy(Path::new("/proc/self/mem"), &destination)
        .await
        .unwrap_err();

    // then
    assert_copied(&directory, &source, &destination);
}
