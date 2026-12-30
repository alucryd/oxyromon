use super::custom_system::*;

/// A Wii U title's folder is one game, named after it.
#[tokio::test]
async fn test() {
    let mut env = custom_library().await;
    let folder = env.fixture("Test Game (USA) (Update)").await;

    let summary = import_with(&mut env, &["-s", "System"], &folder).await;

    assert_eq!(
        summary.message(),
        "Added \"Test Game (USA) (Update)\" as a new game."
    );
    assert!(summary.games[0].complete);
    let tmd = env
        .rom_directory
        .join("System/Test Game (USA) (Update)/tmd.48");
    assert!(tmd.is_file());

    // and again
    let folder = env.fixture("Test Game (USA) (Update)").await;
    let summary = import_with(&mut env, &["-s", "System"], &folder).await;
    assert_eq!(summary.roms, 0);
    assert_eq!(games_of(&mut env, "System").await.len(), 2);
}
