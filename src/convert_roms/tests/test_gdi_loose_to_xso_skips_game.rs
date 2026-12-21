use super::*;

// a conversion of ISOs takes a game's first ROM by name
#[tokio::test]
async fn test_cso_sheet_first() {
    assert_loose_gdi_game_not_converted("CSO", "disc.gdi").await;
}

#[tokio::test]
async fn test_cso_track_first() {
    assert_loose_gdi_game_not_converted("CSO", "zdisc.gdi").await;
}

#[tokio::test]
async fn test_zso_sheet_first() {
    assert_loose_gdi_game_not_converted("ZSO", "disc.gdi").await;
}

#[tokio::test]
async fn test_zso_track_first() {
    assert_loose_gdi_game_not_converted("ZSO", "zdisc.gdi").await;
}
