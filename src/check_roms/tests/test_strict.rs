use super::*;

async fn strict(env: &mut TestEnv, args: &[&str]) -> Result<()> {
    env.run(&[&["check-roms", "-a", "--strict"], args].concat())
        .await
}

#[tokio::test]
async fn test() {
    // given a sound library, then strict passes
    let mut env = library(&["Bad", "Gone", "Good"]).await;
    strict(&mut env, &[]).await.unwrap();

    // but not when it read nothing
    let error = strict(&mut env, &["-g", "No Such Game"]).await.unwrap_err();
    assert_eq!(error.to_string(), "No file was checked");

    // nor when a file is missing, which it passes over without it
    let gone = path_of(&mut env, "Gone").await;
    std::fs::remove_file(gone).unwrap();
    env.run(&["check-roms", "-a"]).await.unwrap();
    let error = strict(&mut env, &[]).await.unwrap_err().to_string();
    assert!(error.contains("2 passed, 1 skipped"), "{error}");

    // nor when one is damaged, reporting only or not
    let bad = path_of(&mut env, "Bad").await;
    env.corrupt(&bad).await;
    strict(&mut env, &["-g", "Bad", "--report-only"])
        .await
        .unwrap_err();
    assert!(bad.is_file());
    let error = strict(&mut env, &["-g", "Bad"]).await.unwrap_err();
    assert!(error.to_string().contains("1 moved to Trash"), "{error}");
    assert!(!bad.exists());
}

#[test]
fn test_only_a_repaired_store() {
    let mut report = Report::default();
    report.add(Status::Repaired, "store", String::new());
    assert_eq!(report.strict_error().unwrap(), "No file was checked");
    report.passed = 1;
    assert_eq!(report.strict_error(), None);
}
