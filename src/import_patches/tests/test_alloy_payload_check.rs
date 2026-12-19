use super::*;

#[tokio::test]
async fn test() {
    let (mut env, inputs, output) = alloy_env().await;
    let path = write_recipe(&env, &payload_recipe(&inputs, &output));
    write_payload(&path);
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let files = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    let recipe = files.iter().find(|f| f.path.ends_with(".toml")).unwrap();
    let stored = recipe.as_common(&mut env.connection).await.unwrap().path;
    std::fs::write(&stored, "not a recipe").unwrap();

    // a broken recipe of another game's ROM is not opened
    env.run(&["check-roms", "-a", "-g", "Game (Japan)"])
        .await
        .unwrap();
    // its own game's check reports it, its ROMs still checked, then fails
    assert!(
        env.run(&["check-roms", "-a", "-g", "Game (Europe)"])
            .await
            .is_err()
    );
    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .iter()
            .all(|file| !file.path.contains("Trash"))
    );
}
