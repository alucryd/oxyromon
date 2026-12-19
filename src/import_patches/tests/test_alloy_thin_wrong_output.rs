use super::*;

#[tokio::test]
async fn test() {
    // given: a system kept in its ORE store, and a recipe pinning an output
    // its inputs do not give
    let (mut env, inputs, output) = alloy_env().await;
    let system = env.system().await;
    env.set_bool("ORE_STORE", true, system.id).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let store = system_directory.join(ore_rs::STORE_DIR);
    let size = output
        .lines()
        .find_map(|line| line.strip_prefix("size = "))
        .unwrap();
    let wrong = format!("[output]\nsha1 = \"{}\"\nsize = {size}\n", "0".repeat(40));
    let path = write_recipe(&env, &recipe(&inputs, &wrong));
    let before = ore_rs::store_size(&store).unwrap();

    // when
    let result = env.run(&["import-patches", path.to_str().unwrap()]).await;

    // then: refused, the store as it was, no ORE, the output without a file
    assert!(result.is_err());
    assert_eq!(ore_rs::store_size(&store).unwrap(), before);
    assert!(!system_directory.join("Game (Europe) (Undub).ore").exists());
    assert!(built_path(&mut env).await.is_none());
}
