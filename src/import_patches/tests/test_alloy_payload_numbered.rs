use super::*;

#[tokio::test]
async fn test() {
    let (mut env, inputs, output) = alloy_env().await;
    let text = payload_recipe(&inputs, &output);
    let first = write_recipe(&env, &text);
    let second = first.with_file_name("Second.toml");
    std::fs::write(&second, &text).unwrap();
    for path in [&first, &second] {
        write_payload(path);
        env.run(&["import-patches", path.to_str().unwrap()])
            .await
            .unwrap();
    }
    let system = env.system().await;
    let files = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(files.len(), 4);
    let first_file = files
        .iter()
        .find(|f| f.path.ends_with("Game (Europe)/sound/voice.bin"))
        .unwrap();
    let numbered = files.iter().find(|f| f.path.ends_with(".toml1")).unwrap();

    // Replacing an earlier patch refreshes derived deltas, leaving this
    // recipe's own files alone. Rebuild directly from the numbered TOML.
    write_recipe(&env, &text);
    write_payload(&first);
    env.run(&["import-patches", "--force", first.to_str().unwrap()])
        .await
        .unwrap();
    std::fs::write(env.rom_directory.join(&first_file.path), [3; 900]).unwrap();
    std::fs::remove_file(built_path(&mut env).await.unwrap()).unwrap();
    let stored = env.rom_directory.join(&numbered.path);
    env.run(&["import-patches", stored.to_str().unwrap()])
        .await
        .unwrap();
    assert!(stored.is_file());
    assert!(built_path(&mut env).await.unwrap().is_file());
    assert_eq!(
        find_patch_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .len(),
        4
    );
}
