use super::*;

#[tokio::test]
async fn test() {
    // given: two GDI games in ZIPs
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.zip_path.as_path(), iso_game.zip_path.as_path()])
        .await;

    // when
    let destination = export_gdi_games(&mut env, "ORIGINAL").await;

    // then: each game's files in a folder of its own
    assert_gdi_folders(&destination, &bin_game, &iso_game, "ORIGINAL");
}
