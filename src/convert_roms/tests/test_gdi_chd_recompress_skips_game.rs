use super::*;

/// The CHD of a GDI set is not rebuilt as a CUE/BIN's.
#[tokio::test]
async fn test() {
    assert_game_a_skipped(
        &[
            ("Game A.gdi", false),
            ("Game A (1).bin", true),
            ("Game A (2).bin", true),
        ],
        "CHD",
        "\"Game A\" is a GDI set, not converted to another CHD, skipping",
    )
    .await;
}
