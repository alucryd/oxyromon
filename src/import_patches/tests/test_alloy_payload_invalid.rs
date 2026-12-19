use super::*;

#[tokio::test]
async fn missing_or_unsafe_files_leave_the_recipe_in_place() {
    let (mut env, inputs, output) = alloy_env().await;
    let text = payload_recipe(&inputs, &output);
    let path = write_recipe(&env, &text);
    let import = ["import-patches", path.to_str().unwrap()];
    assert!(env.run(&import).await.is_err());
    let file = write_payload(&path);
    write_recipe(&env, &text.replace("sound/voice.bin", "../voice.bin"));
    assert!(env.run(&import).await.is_err());
    write_recipe(&env, &text);
    let system = env.system().await;
    let target = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap()
        .join("Game (Europe)/sound");
    std::fs::create_dir_all(&target).unwrap();
    let occupied = target.join("voice.bin");
    std::fs::write(&occupied, b"unmanaged").unwrap();
    assert!(env.run(&import).await.is_err());
    assert_eq!(std::fs::read(&occupied).unwrap(), b"unmanaged");
    std::fs::remove_file(occupied).unwrap();
    #[cfg(unix)]
    {
        write_recipe(&env, &text);
        std::fs::remove_file(&file).unwrap();
        std::os::unix::fs::symlink(&path, &file).unwrap();
        assert!(env.run(&import).await.is_err());
    }
    assert!(file.is_file());
    assert!(path.is_file());
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 2);
}
