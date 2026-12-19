use super::*;

#[tokio::test]
async fn test() {
    let (mut env, inputs, output) = alloy_env().await;
    let path = write_recipe(&env, &payload_recipe(&inputs, &output));
    write_payload(&path);
    let nested = path.with_extension("").join("Trash");
    std::fs::create_dir(&nested).unwrap();
    std::fs::write(nested.join("extra"), b"keep").unwrap();
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["purge-roms", "--trash", "-y"]).await.unwrap();
    let system = env.system().await;
    env.run(&["sort-roms", "-s", &system.name, "-o", "EU", "-y"])
        .await
        .unwrap();
    let files = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(files.len(), 3);
    assert!(
        files
            .iter()
            .any(|f| f.path.ends_with("1G1R/Game (Europe)/sound/voice.bin"))
    );
    assert!(
        files
            .iter()
            .any(|f| f.path.ends_with("1G1R/Game (Europe).toml"))
    );
    for file in &files {
        assert!(env.rom_directory.join(&file.path).is_file());
    }
    let base = find_roms_with_romfile_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|r| r.name == "Game (Europe).3ds")
        .unwrap();
    delete_rom_by_id(&mut env.connection, base.id).await;
    env.run(&["purge-roms", "--orphan", "-y"]).await.unwrap();
    for file in files {
        assert!(!env.rom_directory.join(&file.path).exists());
    }
}
