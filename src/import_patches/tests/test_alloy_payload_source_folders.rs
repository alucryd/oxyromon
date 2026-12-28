use super::*;

/// The folders of the files imported go once empty, but for one that is a
/// system's directory.
#[tokio::test]
async fn test() {
    for is_kept in [false, true] {
        let (mut env, inputs, output) = alloy_env().await;
        if is_kept {
            env.import_games_dat("Other", "1", &[("Game", &[("game.bin", b"game")])])
                .await;
        }
        let path = env.rom_directory.join("Other.toml");
        std::fs::write(&path, payload_recipe(&inputs, &output)).unwrap();
        write_payload(&path);
        env.run(&["import-patches", path.to_str().unwrap()])
            .await
            .unwrap();
        let folder = env.rom_directory.join("Other");
        assert!(!folder.join("sound").exists());
        assert_eq!(folder.exists(), is_kept);
    }
}
