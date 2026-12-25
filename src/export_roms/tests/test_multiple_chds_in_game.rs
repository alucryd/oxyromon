use super::*;

/// "Game A" is held in two CHDs.
async fn assert_skipped(format: &str) {
    assert_game_a_not_exported(
        &[("Game A (1).iso", true), ("Game A (2).iso", true)],
        format,
        "Multiple CHDs found, \"Sega - Dreamcast/Game A (1).chd\" and \"Sega - Dreamcast/Game A (2).chd\", skipping",
    )
    .await;
}

#[tokio::test]
async fn test_to_chd() {
    assert_skipped("CHD").await;
}

#[tokio::test]
async fn test_to_gdi() {
    assert_skipped("GDI").await;
}

#[tokio::test]
async fn test_to_iso() {
    assert_skipped("ISO").await;
}

#[tokio::test]
async fn test_to_original() {
    assert_skipped("ORIGINAL").await;
}

#[tokio::test]
async fn test_to_sevenzip() {
    assert_skipped("7Z").await;
}

#[tokio::test]
async fn test_to_zip() {
    assert_skipped("ZIP").await;
}
