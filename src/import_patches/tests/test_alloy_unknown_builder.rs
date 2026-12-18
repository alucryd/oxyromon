use super::*;

#[tokio::test]
async fn test() {
    // given: a pinned recipe asking for a builder oxyromon lacks
    let (mut env, inputs, output) = alloy_env().await;
    let text = recipe(&inputs, &output).replace(
        "builder = { name = \"ctr\", version = 1 }",
        "builder = { name = \"nonsense\", version = 9 }",
    );
    let path = write_recipe(&env, &text);

    // when
    let result = env.run(&["import-patches", path.to_str().unwrap()]).await;

    // then
    assert!(format!("{:#}", result.unwrap_err()).contains("unsupported"));
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 2);
}
