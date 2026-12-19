use super::*;

#[tokio::test]
async fn test() {
    let (mut env, inputs, output) = alloy_env().await;
    let text = payload_recipe(&inputs, &output);
    let path = write_recipe(&env, &text);
    let source = write_payload(&path);
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    let built = built_path(&mut env).await.unwrap();
    assert!(built.is_file());
    assert!(!path.with_extension("").exists());
    let system = env.system().await;
    let files = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    let patch = files.iter().find(|f| f.path.ends_with(".toml")).unwrap();
    let file = files
        .iter()
        .find(|f| f.parent_id == Some(patch.id))
        .unwrap();
    assert!(file.path.ends_with("Game (Europe)/sound/voice.bin"));
    let stored = env.rom_directory.join(&file.path);
    assert_eq!(std::fs::read(&stored).unwrap(), [2; 900]);
    assert!(find_orphan_romfiles(&mut env.connection).await.is_empty());

    // A duplicate with a different payload must rebuild from the kept copy.
    std::fs::remove_file(built).unwrap();
    let path = write_recipe(&env, &text);
    write_payload(&path);
    std::fs::write(source, [3; 900]).unwrap();
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    assert!(built_path(&mut env).await.unwrap().is_file());

    env.run(&["purge-roms", "--foreign", "--orphan", "-y"])
        .await
        .unwrap();
    env.run(&["check-roms", "-a"]).await.unwrap();
    std::fs::write(stored, [3; 900]).unwrap();
    assert!(env.run(&["check-roms", "-a"]).await.is_err());
}
