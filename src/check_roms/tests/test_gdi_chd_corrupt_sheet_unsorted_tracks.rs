use super::{assert_only_sheet_trashed, gdi_chd_with_sheet_of};
use crate::test_support::{SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given a GDI-backed CHD whose loose disc.gdi no longer parses, its tracks' names in
    // another order than its tracks
    let mut env = TestEnv::new().await;
    let game = gdi_chd_with_sheet_of(
        &mut env,
        SyntheticGdiSpec {
            game_name: "Unsorted Tracks Game (USA)",
            track_names: Some(["low.bin", "audio.raw", "high.bin"]),
            seed: 73,
            ..Default::default()
        },
    )
    .await;
    env.corrupt(&game.gdi_path).await;

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then only the sheet is trashed
    assert_only_sheet_trashed(&mut env, &game).await;
}
