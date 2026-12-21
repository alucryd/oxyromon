use super::*;

#[tokio::test]
async fn test() {
    // given: two GDI games in CHDs, their sheets and IP.BIN loose
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.zip_path.as_path(), iso_game.zip_path.as_path()])
        .await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // when
    let destination = export_gdi_games(&mut env, "ORIGINAL").await;

    // then: each game's sheet, tracks and IP.BIN in a folder of its own
    assert_gdi_folders(&destination, &bin_game, &iso_game, "ORIGINAL");
}
