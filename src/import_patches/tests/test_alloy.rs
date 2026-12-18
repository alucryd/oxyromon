use super::*;

#[tokio::test]
async fn test() {
    // given
    let (mut env, inputs, output) = alloy_env().await;
    let path = write_recipe(&env, &recipe(&inputs, &output));

    // when
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();

    // then: the output is a custom game, built and imported
    let system = env.system().await;
    let games =
        find_games_by_name_and_system_id(&mut env.connection, "Game (Europe) (Undub)", system.id)
            .await;
    let game = games.first().unwrap();
    assert!(game.custom);
    // complete, so check-roms and convert-roms see it
    assert_eq!(game.completion, Completion::Full as i64);
    let rom = find_roms_by_game_id_no_parents(&mut env.connection, game.id)
        .await
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(rom.name, "Game (Europe) (Undub).3ds");
    let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
    let built = std::fs::read(env.rom_directory.join(&romfile.path)).unwrap();
    assert_eq!(sha1_hex(&built), rom.sha1.unwrap());

    // the recipe is a patch of the base card's ROM
    let base = find_roms_with_romfile_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|rom| rom.name == "Game (Europe).3ds")
        .unwrap();
    let patches = find_patches_by_rom_id(&mut env.connection, base.id).await;
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0].name, "Game (Europe) (Undub)");
    let recipe_file = find_romfile_by_id(&mut env.connection, patches[0].romfile_id).await;
    assert!(recipe_file.path.ends_with("Game (Europe).toml"));
    assert!(env.rom_directory.join(&recipe_file.path).is_file());

    // imported again, it is not built again
    let path = write_recipe(&env, &recipe(&inputs, &output));
    env.run(&["import-patches", "--force", path.to_str().unwrap()])
        .await
        .unwrap();
    let rom_again = find_rom_by_id_opt(&mut env.connection, rom.id)
        .await
        .unwrap();
    assert_eq!(rom_again.romfile_id, rom.romfile_id);
    assert_eq!(
        find_patches_by_rom_id(&mut env.connection, base.id)
            .await
            .len(),
        1
    );
}
