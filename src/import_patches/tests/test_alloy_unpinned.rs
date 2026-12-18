use super::*;

#[tokio::test]
async fn test() {
    // given: a recipe whose output is not pinned
    let (mut env, inputs, _) = alloy_env().await;
    let path = write_recipe(&env, &recipe(&inputs, ""));

    // when
    let result = env.run(&["import-patches", path.to_str().unwrap()]).await;

    // then
    assert!(format!("{:#}", result.unwrap_err()).contains("has no [output]"));
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 2);
}
