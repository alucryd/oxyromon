use super::*;

/// `rename_file` falls back to `copy_file` then `remove_file`. The source
/// name is formatted there, and a non-UTF-8 one must not panic.
#[cfg(unix)]
#[tokio::test]
async fn test() {
    use std::os::unix::ffi::OsStrExt;

    let dir = tempfile::TempDir::new().unwrap();
    let source = dir
        .path()
        .join(std::ffi::OsStr::from_bytes(b"\xff\xfe.bin"));
    tokio::fs::write(&source, b"bytes").await.unwrap();
    let dest = dir.path().join("copied.bin");
    let progress_bar = ProgressBar::hidden();

    // when: the same order as the cross-filesystem fallback
    copy_file(&progress_bar, &source, &dest, false)
        .await
        .unwrap();
    remove_file(&progress_bar, &source, false).await.unwrap();

    // then
    assert_eq!(tokio::fs::read(&dest).await.unwrap(), b"bytes");
    assert!(!source.exists());

    // the copy message names its destination, which may be non-UTF-8 too
    let again = dir
        .path()
        .join(std::ffi::OsStr::from_bytes(b"\xff\xfe.out"));
    copy_file(&progress_bar, &dest, &again, false)
        .await
        .unwrap();
    assert_eq!(tokio::fs::read(&again).await.unwrap(), b"bytes");
    remove_file(&progress_bar, &again, false).await.unwrap();
    assert!(!again.exists());
}
