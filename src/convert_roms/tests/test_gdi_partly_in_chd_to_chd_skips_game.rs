use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
    assert_gdi_game_not_converted(env, "CHD").await;
}
