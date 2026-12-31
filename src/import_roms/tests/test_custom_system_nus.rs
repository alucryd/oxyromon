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

/// The dot of a folder's name starts no extension: a taken name is refused
/// rather than cut short.
#[tokio::test]
async fn test_folder_with_a_dot() {
    let mut env = custom_library().await;
    env.import_games_dat(
        "System",
        "2",
        &[("St. Title (USA)", &[("other.rom", b"o")])],
    )
    .await;
    let folder = env.fixture("Test Game (USA) (Update)").await;
    let renamed = folder.with_file_name("St. Title (USA)");
    std::fs::rename(folder, &renamed).unwrap();

    let summary = import_with(&mut env, &["-s", "System"], &renamed).await;

    assert_eq!(
        summary.inputs[0].reason.as_deref(),
        Some("\"St. Title (USA)\" already names another game of the system")
    );
    assert_eq!(games_of(&mut env, "System").await, ["St. Title (USA)"]);
    assert!(renamed.is_dir());
}
