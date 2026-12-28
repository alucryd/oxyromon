use super::*;
use std::os::unix::fs::MetadataExt;

/// The game moved to a folder on another file system since its recipe was
/// imported, and the files stored for the old one go all the same.
#[tokio::test]
async fn test() {
    let Ok(other) = tempfile::TempDir::new_in("/dev/shm") else {
        return;
    };
    let (mut env, inputs, output) = alloy_env().await;
    let device = |path: &Path| std::fs::metadata(path).unwrap().dev();
    if device(other.path()) == device(&env.rom_directory) {
        return;
    }
    let path = write_recipe(&env, &payload_recipe(&inputs, &output));
    let args = ["import-patches", "--force", path.to_str().unwrap()];
    write_payload(&path);
    env.run(&args).await.unwrap();
    let system = env.system().await;
    let old = find_patch_romfiles_by_system_id(&mut env.connection, system.id).await;
    let old = old.into_iter().find(|f| f.parent_id.is_some()).unwrap();

    sqlx::query("UPDATE games SET sorting = ?")
        .bind(Sorting::OneRegion as i64)
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let one_region = get_one_region_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let _ = std::fs::remove_dir(&one_region);
    std::os::unix::fs::symlink(other.path(), &one_region).unwrap();
    write_recipe(&env, &payload_recipe(&inputs, &output));
    write_payload(&path);
    env.run(&args).await.unwrap();

    let new = find_romfiles_by_parent_id(&mut env.connection, old.parent_id.unwrap()).await;
    assert_eq!(new.len(), 1);
    assert_ne!(new[0].path, old.path);
    let new = env.rom_directory.join(&new[0].path);
    assert_eq!(device(&new), device(other.path()));
    assert!(!env.rom_directory.join(&old.path).exists());
}
