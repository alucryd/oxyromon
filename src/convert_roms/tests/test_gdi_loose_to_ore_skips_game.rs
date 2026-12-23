use super::*;

// a conversion of ISOs takes a game's first ROM by name
#[tokio::test]
async fn test_sheet_first() {
    assert_loose_gdi_game_not_converted("ORE", "disc.gdi").await;
}

#[tokio::test]
async fn test_track_first() {
    assert_loose_gdi_game_not_converted("ORE", "zdisc.gdi").await;
}
