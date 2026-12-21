use super::*;

/// A GDI game in a CHD, its `IP.BIN` gone, cannot be exported whole.
#[tokio::test]
async fn test() {
    for (format, expected) in [
        ("ORIGINAL", GDI_BIN_GAME.to_owned()),
        ("ZIP", format!("{GDI_BIN_GAME}.zip")),
        ("7Z", format!("{GDI_BIN_GAME}.7z")),
    ] {
        // given
        let (mut env, bin_game, iso_game) = gdi_games().await;
        env.import_roms(&[bin_game.zip_path.as_path(), iso_game.zip_path.as_path()])
            .await;
        env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
        let system = env.system().await;
        let companion = env
            .system_directory(&system)
            .await
            .join(GDI_ISO_GAME)
            .join("IP.BIN");
        std::fs::remove_file(companion).unwrap();

        // when, then
        assert_only_exported(&mut env, format, "IP.BIN", &expected).await;
    }
}
