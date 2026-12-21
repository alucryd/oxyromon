use super::*;

#[tokio::test]
async fn test() {
    // given: two GDI games in CHDs, their sheets and IP.BIN loose
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.zip_path.as_path(), iso_game.zip_path.as_path()])
        .await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // when
    let destination = export_gdi_games(&mut env, "ZIP").await;

    // then: each game's sheet, tracks and IP.BIN in a ZIP
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from([format!("{GDI_BIN_GAME}.zip"), format!("{GDI_ISO_GAME}.zip")])
    );
    assert_zip_hashes(
        &destination.join(format!("{GDI_BIN_GAME}.zip")),
        &bin_game.file_hashes,
    );
    assert_zip_hashes(
        &destination.join(format!("{GDI_ISO_GAME}.zip")),
        &iso_game.file_hashes,
    );
}
