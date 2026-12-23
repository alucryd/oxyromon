use super::*;

// an export of ISOs takes a game's first ROM by name
#[tokio::test]
async fn test_sheet_first() {
    assert_loose_gdi_game_not_exported("WBFS", "disc.gdi").await;
}

#[tokio::test]
async fn test_track_first() {
    assert_loose_gdi_game_not_exported("WBFS", "zdisc.gdi").await;
}
