use super::*;
use crate::test_support::TestEnv;

/// No sheet is needed to export the track.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_games_in_chds(&[("Game A.bin", true)]).await;

    // when
    let (exported, output) = export_system(&mut env, "ORIGINAL").await;

    // then
    assert!(!output.contains("skipping"), "{output}");
    assert!(exported.contains("Game A.bin"));
    assert!(exported.is_superset(&exported_game_b("ORIGINAL")));
}
