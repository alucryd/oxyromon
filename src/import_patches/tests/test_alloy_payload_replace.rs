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
    let child = files.iter().find(|f| f.parent_id.is_some()).unwrap();
    write_recipe(&env, &recipe(&inputs, &output));
    env.run(&["import-patches", "--force", path.to_str().unwrap()])
        .await
        .unwrap();
    assert!(!env.rom_directory.join(&child.path).exists());
    assert!(
        find_romfiles_by_parent_id(&mut env.connection, child.parent_id.unwrap())
            .await
            .is_empty()
    );
}
