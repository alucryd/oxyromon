use super::*;

/// A game's loose ISO is still converted when another of its ISOs is in a CHD.
#[tokio::test]
async fn test() {
    // given
    let mut env =
        TestEnv::with_games_in_chds(&[("Game A (1).iso", false), ("Game A (2).iso", true)]).await;

    // when
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then
    let (_, rows) = game_state(&mut env, "Game A").await;
    let mut paths: Vec<&str> = rows.iter().map(|(_, _, path)| path.as_str()).collect();
    paths.sort();
    assert_eq!(
        paths,
        [
            "Sega - Dreamcast/Game A (1).chd",
            "Sega - Dreamcast/Game A (2).chd"
        ]
    );
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(game_state(&mut env, "Game A").await.1, rows);
}
