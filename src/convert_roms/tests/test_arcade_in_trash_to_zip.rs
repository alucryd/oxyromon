use super::*;
use crate::test_support::dir_entry_names;
use std::collections::HashSet;

#[tokio::test]
async fn test() {
    // given good files of two games in Trash, where check-roms moves those it
    // can't read at that moment
    let (mut env, staged) = TestEnv::with_staged_arcade_games(false).await;
    env.import_roms(&[&staged]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let trash = system_directory.join("Trash");
    let mut trashed = vec![];
    for (game, name) in [("game", "1.rom"), ("game", "2.rom"), ("other", "3.rom")] {
        let path = system_directory.join(game).join(name);
        trashed.push((trash.join(name), std::fs::read(&path).unwrap()));
        env.corrupt(&path).await;
    }
    env.run(&["check-roms", "-a"]).await.unwrap();
    for (path, data) in &trashed {
        assert!(path.is_file());
        std::fs::write(path, data).unwrap();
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
