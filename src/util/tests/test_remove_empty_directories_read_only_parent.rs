use super::*;
use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;

/// Runs the function on a directory in a read-only one, with a file in it or empty.
/// Returns the directory too, and what holds it.
async fn remove(has_file: bool) -> (TempDir, PathBuf, Result<()>) {
    let root = TempDir::new().unwrap();
    let parent = root.path().join("parent");
    let directory = parent.join("directory");
    std::fs::create_dir_all(&directory).unwrap();
    if has_file {
        std::fs::write(directory.join("other.rom"), b"other").unwrap();
    }
    std::fs::set_permissions(&parent, Permissions::from_mode(0o500)).unwrap();
    let kept_directories = HashSet::from([root.path().to_path_buf()]);

    let result = remove_empty_directories(&directory, &kept_directories).await;

    std::fs::set_permissions(&parent, Permissions::from_mode(0o700)).unwrap();
    (root, directory, result)
}

/// It cannot be deleted, which is no error while a file is in it.
#[tokio::test]
async fn test_with_a_file() {
    let (_root, directory, result) = remove(true).await;

    result.unwrap();
    assert!(directory.join("other.rom").is_file());
}

/// The error is why it was not deleted, though it could be read.
#[tokio::test]
async fn test_empty() {
    let (_root, directory, result) = remove(false).await;

    // root deletes it all the same
    if !directory.exists() {
        return;
    }
    let error = result.unwrap_err();
    let cause = error.root_cause().downcast_ref::<std::io::Error>().unwrap();
    assert_eq!(cause.kind(), ErrorKind::PermissionDenied);
}
