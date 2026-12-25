use super::*;

/// "Game A" is held in two CHDs.
async fn assert_skipped(format: &str) {
    assert_game_a_skipped(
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
async fn test_to_ore() {
    assert_skipped("ORE").await;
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
