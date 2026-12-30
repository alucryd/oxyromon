use super::*;

/// A damaged file Trash cannot take stays, said to be there, and the check
/// goes on, to fail in the end.
#[tokio::test]
async fn test() {
    let mut env = library(&["Bad", "Good"]).await;
    let bad = path_of(&mut env, "Bad").await;
    env.corrupt(&bad).await;
    let system = env.system().await;
    std::fs::write(env.system_directory(&system).await.join("Trash"), "").unwrap();

    let report = checked(&mut env, &[]).await;

    assert_eq!(report.message(), "1 passed, 1 failed");
    assert_eq!(report.findings[0].status, Status::Failed);
    assert!(report.findings[0].reason.contains("could not be moved"));
    assert!(bad.is_file());
    assert_eq!(path_of(&mut env, "Bad").await, bad);

    // only reporting, there was nothing to move
    env.run(&["check-roms", "-a", "--report-only"])
        .await
        .unwrap();
    let error = env.run(&["check-roms", "-a"]).await.unwrap_err();
    let error = error.to_string();
    assert!(error.contains("Bad.rom\" could not be moved"), "{error}");
}
