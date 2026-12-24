use super::{assert_only_sheet_trashed, gdi_chd_with_sheet};
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI-backed CHD whose loose disc.gdi lists its tracks, two of them swapped
    let mut env = TestEnv::new().await;
    let game = gdi_chd_with_sheet(&mut env, "Swapped Sheet Game (USA)", 75).await;
    std::fs::write(
        &game.gdi_path,
        "3\n1 0 4 2352 track03.bin 0\n2 450 0 2352 track02.raw 0\n3 45000 4 2352 track01.bin 0\n",
    )
    .unwrap();

    // when
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then only the sheet is trashed
    assert_only_sheet_trashed(&mut env, &game).await;
}
