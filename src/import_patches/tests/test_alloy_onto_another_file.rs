use super::*;
use crate::test_support::RecordingTerm;

#[tokio::test]
async fn test() {
    // given: a file the database does not know where the output would go
    let (mut env, inputs, output) = alloy_env().await;
    let system = env.system().await;
    let taken = env
        .system_directory(&system)
        .await
        .join("Game (Europe) (Undub).3ds");
    std::fs::write(&taken, b"another file").unwrap();
    let path = write_recipe(&env, &recipe(&inputs, &output));
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    let result = env.run(&["import-patches", path.to_str().unwrap()]).await;

    // then: refused, the file as it was, the output without one
    assert!(result.is_err());
    assert_eq!(std::fs::read(&taken).unwrap(), b"another file");
    assert!(built_path(&mut env).await.is_none());
    let printed = term.contents();
    assert!(!printed.contains("Built \""), "{printed}");
}

#[tokio::test]
async fn completion_follows_the_missing_file() {
    // given: an alloy built and zipped, then its ZIP deleted, and a file the
    // database does not know where it would be built again
    let (mut env, inputs, output) = alloy_env().await;
    let text = recipe(&inputs, &output);
    let path = write_recipe(&env, &text);
    env.run(&["import-patches", path.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    let built = built_path(&mut env).await.unwrap();
    assert_eq!(built.extension().unwrap(), "zip");
    std::fs::remove_file(&built).unwrap();
    std::fs::write(built.with_extension("3ds"), b"another file").unwrap();

    // when
    let path = write_recipe(&env, &text);
    let result = env.run(&["import-patches", path.to_str().unwrap()]).await;

    // then: refused, and the game no longer complete
    assert!(result.is_err());
    let system = env.system().await;
    let game =
        find_games_by_name_and_system_id(&mut env.connection, "Game (Europe) (Undub)", system.id)
            .await
            .remove(0);
    assert_ne!(game.completion, Completion::Full as i64);
}
