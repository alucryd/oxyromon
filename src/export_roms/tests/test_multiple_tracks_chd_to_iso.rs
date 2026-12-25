use super::*;
use crate::test_support::TestEnv;

/// An ISO holds one track: a CD of several is left out.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_games_in_chds(&[
        ("Game A.cue", false),
        ("Game A (1).bin", true),
        ("Game A (2).bin", true),
    ])
    .await;

    // when
    let (exported, _) = export_system(&mut env, "ISO").await;

    // then
    assert_eq!(exported, exported_game_b("ISO"));
}
