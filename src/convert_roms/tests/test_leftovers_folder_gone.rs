use super::*;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let leftovers = Leftovers {
        folder: Some(env.rom_directory.join("gone")),
        ..Default::default()
    };
    let transaction = begin_transaction(&mut env.connection).await;

    // when
    let result = leftovers
        .commit_then_delete(transaction, &env.progress_bar)
        .await;

    // then a folder another process deleted meanwhile does not stop the run
    assert!(result.is_ok());
}
