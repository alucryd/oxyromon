use super::*;

/// "Game A" is a CD whose DAT lists no CUE sheet.
async fn assert_skipped(format: &str) {
    assert_game_a_not_exported(
        &[("Game A.bin", true)],
        format,
        "No CUE file for \"Sega - Dreamcast/Game A.chd\", skipping",
    )
    .await;
}

#[tokio::test]
async fn test_to_sevenzip() {
    assert_skipped("7Z").await;
}

#[tokio::test]
async fn test_to_zip() {
    assert_skipped("ZIP").await;
}
