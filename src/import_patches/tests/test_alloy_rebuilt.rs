use super::*;

#[tokio::test]
async fn test() {
    // given: an alloy built, then its file deleted
    let (mut env, inputs, output) = alloy_env().await;
    let text = recipe(&inputs, &output);
    let path = write_recipe(&env, &text);
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    let built = built_path(&mut env).await.unwrap();
    std::fs::remove_file(&built).unwrap();

    // when: the same recipe imported again, its name taken
    let path = write_recipe(&env, &text);
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();

    // then: built again
    let built = built_path(&mut env).await.unwrap();
    assert!(built.is_file());
}
