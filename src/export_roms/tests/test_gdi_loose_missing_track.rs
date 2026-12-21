use super::*;

/// Exports two loose GDI games to `format`, `track` of the first gone from
/// the library, and checks only `expected` is written.
async fn assert_skipped(format: &str, track: &str, expected: &str) {
    let (mut env, bin_game, iso_game) = gdi_games().await;
    env.import_roms(&[bin_game.folder.as_path(), iso_game.folder.as_path()])
        .await;
    let system = env.system().await;
    let folder = env.system_directory(&system).await.join(GDI_BIN_GAME);
    std::fs::remove_file(folder.join(track)).unwrap();

    assert_only_exported(&mut env, format, track, expected).await;
}

#[tokio::test]
async fn test_to_chd() {
    for track in ["track02.raw", "track03.bin"] {
        assert_skipped("CHD", track, &format!("{GDI_ISO_GAME}.chd")).await;
    }
}

#[tokio::test]
async fn test_to_gdi() {
    for track in ["track02.raw", "track03.bin"] {
        assert_skipped("GDI", track, GDI_ISO_GAME).await;
    }
}
