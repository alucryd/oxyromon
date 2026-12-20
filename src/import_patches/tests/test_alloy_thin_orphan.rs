use super::*;

/// A thin alloy built into the store, then left as a build that failed
/// between landing its ORE and linking it: the ORE and its store
/// references in place, no romfile row, the output ROM without a file.
async fn orphaned() -> (crate::test_support::TestEnv, String, PathBuf, PathBuf) {
    let (mut env, inputs, output) = alloy_env().await;
    let system = env.system().await;
    env.set_bool("ORE_STORE", true, system.id).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let store = system_directory.join(ore_rs::STORE_DIR);
    let recipe = recipe(&inputs, &output);
    let path = write_recipe(&env, &recipe);
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    let built = built_path(&mut env).await.unwrap();
    let game =
        find_games_by_name_and_system_id(&mut env.connection, "Game (Europe) (Undub)", system.id)
            .await
            .remove(0);
    let rom = find_roms_by_game_id_no_parents(&mut env.connection, game.id)
        .await
        .remove(0);
    update_rom_romfile(&mut env.connection, rom.id, None).await;
    delete_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
    assert!(built_path(&mut env).await.is_none());
    assert!(built.is_file());
    (env, recipe, built, store)
}

/// Whether the store's chunk references match its games: a recount saves
/// the index only when a count was off.
fn references_hold(store: &Path) -> bool {
    let before = ore_rs::index_stamp(store);
    ore_rs::recount(store, &mut |_| {}).unwrap();
    ore_rs::index_stamp(store) == before
}

#[tokio::test]
async fn importing_the_recipe_again_builds_over_it() {
    // given
    let (mut env, recipe, built, store) = orphaned().await;

    // when, the recipe's import having taken its file
    let path = write_recipe(&env, &recipe);
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();

    // then: the ORE is written over and linked, its old references given
    // back rather than counted twice
    assert_eq!(built_path(&mut env).await.unwrap(), built);
    assert!(references_hold(&store));
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert!(built.is_file());
}

#[tokio::test]
async fn importing_the_stray_ore_links_it() {
    // given
    let (mut env, _, built, store) = orphaned().await;

    // when
    env.run(&["import-roms", built.to_str().unwrap()])
        .await
        .unwrap();

    // then: matched to the output ROM by what it decodes to, in place
    assert_eq!(built_path(&mut env).await.unwrap(), built);
    assert!(references_hold(&store));
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert!(built.is_file());

    // and the probe tells drift: the ORE gone behind the store's back, its
    // references are counted off
    std::fs::remove_file(&built).unwrap();
    assert!(!references_hold(&store));
}
