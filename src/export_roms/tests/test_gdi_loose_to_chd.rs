use super::*;

#[tokio::test]
async fn test() {
    // given: two loose GDI games
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.folder.as_path(), iso_game.folder.as_path()])
        .await;

    // when
    let destination = export_gdi_games(&mut env, "CHD").await;

    // then: a 3-track GD-ROM CHD named after each game
    assert_gdi_chds(&destination).await;
}
