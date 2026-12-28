use super::*;
use crate::test_support::snapshot;

/// The recipe and the files stored for it, and those given, are all as they
/// were when the database refuses the replacement.
async fn assert_nothing_changes(new_name: &str) {
    let (mut env, inputs, output) = alloy_env().await;
    let text = payload_recipe(&inputs, &output);
    let path = write_recipe(&env, &text);
    let args = ["import-patches", "--force", path.to_str().unwrap()];
    write_payload(&path);
    env.run(&args).await.unwrap();
    let system = env.system().await;
    let stored = |files: Vec<Romfile>| {
        files
            .into_iter()
            .map(|f| (f.id, f.path))
            .collect::<Vec<_>>()
    };
    let rows = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    let rows = stored(rows);
    // a folder's own time changes with the copies made in it
    let files = |directory: &Path| {
        let mut entries = snapshot(directory);
        entries.retain(|(path, ..)| !path.is_dir());
        entries
    };
    let library = files(&env.rom_directory);

    let old = write_payload(&path);
    let new = path.with_extension("").join(new_name);
    std::fs::remove_file(old).unwrap();
    std::fs::write(&new, [9; 900]).unwrap();
    write_recipe(&env, &text.replace("sound/voice.bin", new_name));
    sqlx::query(
        "CREATE TRIGGER refuse BEFORE INSERT ON romfiles
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(&mut *env.connection)
    .await
    .unwrap();
    let error = env.run(&args).await.unwrap_err();
    assert!(format!("{error:#}").contains("refused"), "{error:#}");

    let left = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(stored(left), rows);
    assert_eq!(files(&env.rom_directory), library);
    assert!(path.is_file());
    assert_eq!(std::fs::read(&new).unwrap(), [9; 900]);
}

#[tokio::test]
async fn a_file_replaced() {
    assert_nothing_changes("sound/voice.bin").await;
}

#[tokio::test]
async fn a_file_no_longer_in_the_recipe() {
    assert_nothing_changes("sound/other.bin").await;
}
