use super::*;

/// "Game A" is a GDI set whose tracks are in a CHD.
#[tokio::test]
async fn test() {
    assert_game_a_not_exported(
        &[
            ("Game A.gdi", false),
            ("Game A (1).bin", true),
            ("Game A (2).bin", true),
        ],
        "CHD",
        "\"Game A\" is a GDI set, not exported to CHD, skipping",
    )
    .await;
}
