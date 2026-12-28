use super::*;
use crate::test_support::RecordingTerm;

/// The paths of the recipe's payload files, as stored.
async fn stored(env: &mut crate::test_support::TestEnv) -> Vec<PathBuf> {
    let system = env.system().await;
    let mut paths = vec![];
    for file in find_patch_romfiles_by_system_id(&mut env.connection, system.id).await {
        if file.parent_id.is_some() {
            paths.push(file.as_common(&mut env.connection).await.unwrap().path);
        }
    }
    paths
}

#[tokio::test]
async fn test() {
    let (mut env, inputs, output) = alloy_env().await;
    let path = write_recipe(&env, &payload_recipe(&inputs, &output));
    let args = ["import-patches", "--force", path.to_str().unwrap()];
    write_payload(&path);
    env.run(&args).await.unwrap();
    let [voice] = stored(&mut env).await.try_into().unwrap();
    let folder = voice.parent().unwrap().to_path_buf();
    assert!(folder.ends_with("sound"));

    // the managed folder `sound`, an empty folder left in it, replaced by
    // a file `sound`
    std::fs::create_dir_all(folder.join("empty/deeper")).unwrap();
    let root = path.with_extension("");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("sound"), [2; 900]).unwrap();
    write_recipe(
        &env,
        &payload_recipe(&inputs, &output).replace("sound/voice.bin", "sound"),
    );
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&args).await.unwrap();
    let printed = term.contents();
    assert!(!printed.contains("Failed to delete"), "{printed}");
    assert_eq!(stored(&mut env).await, std::slice::from_ref(&folder));
    assert!(folder.is_file());

    // and back: the managed file `sound` replaced by a folder
    let _ = std::fs::remove_file(root.join("sound"));
    write_payload(&path);
    write_recipe(&env, &payload_recipe(&inputs, &output));
    env.run(&args).await.unwrap();
    assert_eq!(stored(&mut env).await, std::slice::from_ref(&voice));
    assert!(voice.is_file());

    // a file the recipe does not manage stays, and the replacement is refused
    std::fs::write(folder.join("mine.bin"), [3; 10]).unwrap();
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("sound"), [2; 900]).unwrap();
    write_recipe(
        &env,
        &payload_recipe(&inputs, &output).replace("sound/voice.bin", "sound"),
    );
    assert!(env.run(&args).await.is_err());
    assert!(folder.join("mine.bin").is_file() && voice.is_file());
}
