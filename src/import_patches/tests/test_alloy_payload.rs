use super::*;

#[tokio::test]
async fn test() {
    // given: a pinned recipe with a payload folder beside it
    let (mut env, inputs, output) = alloy_env().await;
    let path = write_recipe(&env, &recipe(&inputs, &output));
    std::fs::create_dir(path.with_extension("")).unwrap();

    // when
    let result = env.run(&["import-patches", path.to_str().unwrap()]).await;

    // then
    assert!(format!("{:#}", result.unwrap_err()).contains("carries files"));
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 2);
}
