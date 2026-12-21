use super::*;

#[tokio::test]
async fn test() {
    // given: two loose GDI games
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.folder.as_path(), iso_game.folder.as_path()])
        .await;

    // when
    let destination = export_gdi_games(&mut env, "GDI").await;

    // then: each game's sheet and tracks, .iso ones included, in a folder of its own, its IP.BIN left out
    assert_gdi_folders(&destination, &bin_game, &iso_game, "GDI");
}
