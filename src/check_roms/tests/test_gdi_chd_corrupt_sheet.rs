use super::{assert_only_sheet_trashed, gdi_chd_with_sheet};
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI-backed CHD whose loose disc.gdi no longer parses
    let mut env = TestEnv::new().await;
    let game = gdi_chd_with_sheet(&mut env, "Sheet Game (USA)", 71).await;
    env.corrupt(&game.gdi_path).await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then only the sheet is trashed
    assert_only_sheet_trashed(&mut env, &game).await;
}
