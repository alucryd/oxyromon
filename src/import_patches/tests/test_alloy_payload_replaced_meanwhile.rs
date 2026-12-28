use super::*;

/// Another import replaces the files stored for a recipe while this one makes
/// its copies: it is those files that this one then replaces.
#[tokio::test]
async fn test() {
    let (mut env, inputs, output) = alloy_env().await;
    let text = payload_recipe(&inputs, &output);
    let path = write_recipe(&env, &text);
    write_payload(&path);
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();

    let path = write_recipe(&env, &text);
    write_payload(&path);
    let recipe = crate::alloy::open_recipe(&path).unwrap();
    let rom_id = sqlx::query_scalar::<_, i64>("SELECT rom_id FROM patches")
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    let patch = find_patches_by_rom_id(&mut env.connection, rom_id)
        .await
        .remove(0);
    let old = find_stored(&mut env.connection, Some(&patch))
        .await
        .unwrap()
        .unwrap();
    let existing = Some((&patch, &old));
    let mut import =
        payload::Import::prepare(&mut env.connection, Some(&recipe), &old.path, existing)
            .await
            .unwrap();
    import.stage(&ProgressBar::hidden()).await.unwrap();

    let directory = path.parent().unwrap().join("meanwhile");
    std::fs::create_dir(&directory).unwrap();
    let other = directory.join(path.file_name().unwrap());
    std::fs::write(&other, text.replace("sound/voice.bin", "sound/other.bin")).unwrap();
    let file = write_payload(&other);
    std::fs::rename(&file, file.with_file_name("other.bin")).unwrap();
    env.run(&["import-patches", "--force", other.to_str().unwrap()])
        .await
        .unwrap();
    let files = find_romfiles_by_parent_id(&mut env.connection, patch.romfile_id).await;
    assert_eq!(files.len(), 1);
    assert!(files[0].path.ends_with("sound/other.bin"));

    let system = env.system().await;
    import
        .check(&mut env.connection, true, &old.path, existing)
        .await
        .unwrap();
    import
        .store(&mut env.connection, patch.romfile_id, system.id)
        .await
        .unwrap();
    let mut swap = Swap::default();
    import.swap(&mut swap).unwrap();
    swap.keep(&ProgressBar::hidden());

    let replaced = env.rom_directory.join(&files[0].path);
    let files = find_romfiles_by_parent_id(&mut env.connection, patch.romfile_id).await;
    assert_eq!(files.len(), 1);
    assert!(files[0].path.ends_with("sound/voice.bin"));
    assert!(env.rom_directory.join(&files[0].path).is_file());
    assert!(!replaced.exists());
}
