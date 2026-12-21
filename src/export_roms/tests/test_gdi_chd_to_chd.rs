use super::*;

#[tokio::test]
async fn test() {
    // given: two GDI games in CHDs, their sheets and IP.BIN loose
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.zip_path.as_path(), iso_game.zip_path.as_path()])
        .await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // when
    let destination = export_gdi_games(&mut env, "CHD").await;

    // then: both CHDs copied, the loose files not taken for games of their own
    assert_gdi_chds(&destination).await;
}
