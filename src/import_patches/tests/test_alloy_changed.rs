use super::*;

#[tokio::test]
async fn test() {
    // given: an alloy built
    let (mut env, inputs, output) = alloy_env().await;
    let path = write_recipe(&env, &recipe(&inputs, &output));
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    let built = built_path(&mut env).await.unwrap();
    let sha1 = sha1_hex(&std::fs::read(&built).unwrap());

    // when: another recipe of that name, pinning another output, imported
    // without --force
    let changed = "[output]\nsha1 = \"0000000000000000000000000000000000000000\"\nsize = 1\n";
    let path = write_recipe(&env, &recipe(&inputs, changed));
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();

    // then: skipped, the output still the first recipe's
    let system = env.system().await;
    let game =
        find_games_by_name_and_system_id(&mut env.connection, "Game (Europe) (Undub)", system.id)
            .await
            .remove(0);
    let rom = find_roms_by_game_id_no_parents(&mut env.connection, game.id)
        .await
        .remove(0);
    assert_eq!(rom.sha1.unwrap(), sha1);
    assert_eq!(built_path(&mut env).await.unwrap(), built);
}
