use super::custom_system::*;

/// A later DAT for the system keeps the game and its file.
#[tokio::test]
async fn test() {
    let mut env = custom_library().await;
    let path = write(&env, NEW);
    import_with(&mut env, &["-s", "System"], &path).await;

    env.import_games_dat(
        "System",
        "2",
        &[("Known", &[KNOWN]), ("Other", &[("o", b"o")])],
    )
    .await;

    assert_eq!(
        games_of(&mut env, "System").await,
        ["Known", "New Game (Europe)", "Other"]
    );
    let romfile = env.single_romfile().await;
    assert!(env.romfile_path(&romfile).is_file());
}
