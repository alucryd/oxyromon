use super::*;

#[tokio::test]
async fn test() {
    // given: a third input the collection does not hold
    let (mut env, inputs, output) = alloy_env().await;
    let inputs = format!("{inputs}[[inputs]]\nsha1 = \"{}\"\n", "0".repeat(40));
    let path = write_recipe(&env, &recipe(&inputs, &output));

    // when
    let result = env.run(&["import-patches", path.to_str().unwrap()]).await;

    // then: nothing is imported
    assert!(format!("{:#}", result.unwrap_err()).contains("is not in the collection"));
    let system = env.system().await;
    assert!(
        find_games_by_name_and_system_id(&mut env.connection, "Game (Europe) (Undub)", system.id)
            .await
            .is_empty()
    );
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 2);
}
