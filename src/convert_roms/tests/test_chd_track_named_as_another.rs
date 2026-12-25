use super::*;

/// The CHD's first track is to be named as its second is until it is renamed.
#[tokio::test]
async fn test() {
    assert_game_a_skipped(
        &[
            ("Game A.cue", false),
            ("Game A.2.bin", true),
            ("Game A.3.bin", true),
        ],
        "ORIGINAL",
        "\"Game A.2.bin\" is the name another track of \"Sega - Dreamcast/Game A.chd\" is first extracted under, skipping",
    )
    .await;
}
