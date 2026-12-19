use super::*;

#[tokio::test]
async fn test() {
    let (mut env, inputs, output) = alloy_env().await;
    let text = payload_recipe(&inputs, &output);
    let path = env.tmp_directory.join("upload.zip");
    let system = env.system().await;
    let base = find_roms_with_romfile_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|r| r.name == "Game (Europe).3ds")
        .unwrap();
    let id = base.id.to_string();
    let args = ["import-patches", "--rom", &id, path.to_str().unwrap()];
    for invalid in ["Undub/../escape", "Other/voice.bin", "Other.toml"] {
        bundle(&path, &text, invalid);
        assert!(env.run(&args).await.is_err());
    }
    bundle(&path, &text, "Undub/sound/voice.bin");
    env.run(&args).await.unwrap();
    assert!(built_path(&mut env).await.unwrap().is_file());
}
