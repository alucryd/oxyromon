use super::*;
use crate::test_support::TestEnv;

/// An official game whose name cannot be parsed is skipped, and its clones,
/// whose names can, are still imported, without a parent.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;

    // when
    env.import_dat_replacing(
        "Test System (20200721) (Parent-Clone).dat",
        &[
            (
                "<game name=\"Test Game (USA, Europe)\">",
                "<game name=\"Test Game (USA\">",
            ),
            (
                "cloneof=\"Test Game (USA, Europe)\"",
                "cloneof=\"Test Game (USA\"",
            ),
        ],
    )
    .await;

    // then
    let games = find_games(&mut env.connection).await;
    assert_eq!(games.len(), 5);
    assert!(!games.iter().any(|game| game.name == "Test Game (USA"));
    let clone = games
        .iter()
        .find(|game| game.name == "Test Game (Japan)")
        .unwrap();
    assert_eq!(clone.parent_id, None);
    assert_eq!(find_roms(&mut env.connection).await.len(), 5);
}
