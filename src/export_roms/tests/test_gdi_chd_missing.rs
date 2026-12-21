use super::*;

/// A GDI game whose CHD is gone is skipped, an earlier export of it left alone.
#[tokio::test]
async fn test() {
    // given
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.zip_path.as_path(), iso_game.zip_path.as_path()])
        .await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let system = env.system().await;
    let chd = env
        .system_directory(&system)
        .await
        .join(format!("{GDI_BIN_GAME}.chd"));
    let bytes = std::fs::read(&chd).unwrap();
    std::fs::remove_file(chd).unwrap();

    // when, then
    let good_chd = format!("{GDI_ISO_GAME}.chd");
    let bad_chd = format!("{GDI_BIN_GAME}.chd");
    let destination = assert_only_exported(&mut env, "CHD", &bad_chd, &good_chd).await;
    assert_gdrom_chd(&destination.join(good_chd), 3).await;

    // when
    std::fs::write(destination.join(&bad_chd), &bytes).unwrap();
    export_gdi_games(&mut env, "CHD").await;

    // then
    assert_gdi_chds(&destination).await;
    assert_eq!(std::fs::read(destination.join(bad_chd)).unwrap(), bytes);
}
