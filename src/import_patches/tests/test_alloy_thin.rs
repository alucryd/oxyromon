use super::*;

#[tokio::test]
async fn test() {
    // given: a system kept in its ORE store, both cards thin OREs
    let (mut env, inputs, output) = alloy_env().await;
    let system = env.system().await;
    env.set_bool("ORE_STORE", true, system.id).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let store = system_directory.join(ore_rs::STORE_DIR);
    let path = write_recipe(&env, &recipe(&inputs, &output));

    // when
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();

    // then: the output is a thin ORE in the store, named after its game,
    // its image never written to the collection
    let built = built_path(&mut env).await.unwrap();
    assert_eq!(built, system_directory.join("Game (Europe) (Undub).ore"));
    let mut reader = ore_rs::Reader::open(&built).unwrap();
    assert!(reader.store_uuid().is_some());
    assert_eq!(reader.store_uuid(), {
        let base = system_directory.join("Game (Europe).ore");
        ore_rs::Reader::inspect(&base).unwrap().store_uuid()
    });
    let mut image = vec![0; reader.size() as usize];
    reader.read_at(0, &mut image).unwrap();
    let game =
        find_games_by_name_and_system_id(&mut env.connection, "Game (Europe) (Undub)", system.id)
            .await
            .remove(0);
    assert_eq!(game.completion, Completion::Full as i64);
    let rom = find_roms_by_game_id_no_parents(&mut env.connection, game.id)
        .await
        .remove(0);
    assert_eq!(sha1_hex(&image), rom.sha1.unwrap());
    assert!(!system_directory.join("Game (Europe) (Undub).3ds").exists());
    assert!(store.is_dir());

    // and it checks as any ROM
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert!(built.is_file());
}
