use super::*;
use crate::test_support::dir_entry_names;
use std::collections::HashSet;

#[tokio::test]
async fn test() {
    // given good files of two games in Trash
    let (mut env, staged) = TestEnv::with_staged_arcade_games(false).await;
    env.import_roms(&[&staged]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let trash = system_directory.join("Trash");
    for (game, name) in [("game", "1.rom"), ("game", "2.rom"), ("other", "3.rom")] {
        env.trash(&system_directory.join(game).join(name)).await;
    }

    // when
    env.run(&["convert-roms", "-a", "-g", "game", "-f", "ZIP"])
        .await
        .unwrap();

    // then
    assert!(system_directory.join("game.zip").is_file());
    assert_eq!(
        dir_entry_names(&trash),
        HashSet::from(["3.rom".to_string()])
    );

    // when
    env.run(&["convert-roms", "-a", "-f", "ZIP"]).await.unwrap();

    // then
    assert!(system_directory.join("other.zip").is_file());
    assert!(!trash.exists());
}
