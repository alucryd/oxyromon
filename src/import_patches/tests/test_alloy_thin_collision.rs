use super::*;

#[tokio::test]
async fn test() {
    // given: a system kept in its ORE store, and the file the output would
    // take already another ROM's, as a system sharing the directory may hold
    let (mut env, inputs, output) = alloy_env().await;
    let system = env.system().await;
    env.set_bool("ORE_STORE", true, system.id).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let taken = system_directory.join("Game (Europe) (Undub).ore");
    let japan = find_roms_with_romfile_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|rom| rom.name == "Game (Japan).3ds")
        .unwrap();
    let romfile = find_romfile_by_id(&mut env.connection, japan.romfile_id.unwrap()).await;
    let japan_path = env.rom_directory.join(&romfile.path);
    std::fs::rename(&japan_path, &taken).unwrap();
    let relative = taken.strip_prefix(&env.rom_directory).unwrap();
    update_romfile(
        &mut env.connection,
        romfile.id,
        relative.to_str().unwrap(),
        romfile.size as u64,
        romfile.system_id,
    )
    .await
    .unwrap();
    let bytes = std::fs::read(&taken).unwrap();
    let path = write_recipe(&env, &recipe(&inputs, &output));

    // when
    let result = env.run(&["import-patches", path.to_str().unwrap()]).await;

    // then: refused, the other ROM's file as it was, the output without one
    assert!(result.is_err());
    assert_eq!(std::fs::read(&taken).unwrap(), bytes);
    assert!(built_path(&mut env).await.is_none());
}
