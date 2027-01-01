use super::*;

#[tokio::test]
async fn truncated_container() {
    let mut env = TestEnv::new().await;
    let path = env.tmp_directory.join("broken");
    std::fs::write(&path, b"ORE1").unwrap();
    let text = identify(&mut env, &path, false).await;
    assert!(
        text.contains("ORE (signature)")
            && text.contains("SHA-1:")
            && text.contains("Could not read format details"),
        "{text}"
    );
    let matches = subcommand()
        .try_get_matches_from(["identify", "."])
        .unwrap();
    assert!(
        main(&mut env.connection, &matches, &env.progress_bar)
            .await
            .is_err()
    );
}
