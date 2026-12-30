use super::*;

/// A file that is not there, or that cannot be opened, was not verified. It is
/// neither passed nor failed, and the files after it are checked.
#[tokio::test]
async fn test() {
    let mut env = library(&["Gone", "Loop", "Sound"]).await;
    let gone = path_of(&mut env, "Gone").await;
    let looping = path_of(&mut env, "Loop").await;
    std::fs::remove_file(&gone).unwrap();
    std::fs::remove_file(&looping).unwrap();
    std::os::unix::fs::symlink(&looping, &looping).unwrap();
    let rows = env.rows().await;

    let report = checked(&mut env, &[]).await;

    assert_eq!(report.message(), "1 passed, 2 skipped");
    assert!(report.findings[0].1.reason.contains("is missing"));
    assert!(report.findings[1].1.reason.contains("cannot be read"));
    assert_eq!(env.rows().await, rows);
    env.run(&["check-roms", "-a"]).await.unwrap();
}
