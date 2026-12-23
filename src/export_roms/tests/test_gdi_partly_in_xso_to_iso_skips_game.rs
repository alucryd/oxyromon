use super::*;
use crate::test_support::TestEnv;

async fn assert_not_exported(xso_type: XsoType, gdi_name: &str) {
    let env = TestEnv::with_gdi_game_partly_in_xso_and_disc(gdi_name, xso_type).await;
    assert_gdi_game_not_exported(env, "ISO").await;
}

// an export of CSOs or ZSOs takes a game's first ROM by name
#[tokio::test]
async fn test_cso_sheet_first() {
    assert_not_exported(XsoType::Cso, "disc.gdi").await;
}

#[tokio::test]
async fn test_cso_track_first() {
    assert_not_exported(XsoType::Cso, "zdisc.gdi").await;
}

#[tokio::test]
async fn test_zso_sheet_first() {
    assert_not_exported(XsoType::Zso, "disc.gdi").await;
}

#[tokio::test]
async fn test_zso_track_first() {
    assert_not_exported(XsoType::Zso, "zdisc.gdi").await;
}
