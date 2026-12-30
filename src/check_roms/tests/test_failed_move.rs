use super::*;

/// A damaged file Trash cannot take stays, said to be there, and the check
/// goes on.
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
}
