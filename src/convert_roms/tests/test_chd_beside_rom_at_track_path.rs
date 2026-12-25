use super::*;

/// A loose ROM has the name the CHD's first track is extracted under, before the
/// track gets its own.
async fn assert_skipped(roms: &[(&str, bool)]) {
    assert_game_a_skipped(roms, "ORIGINAL", "Game A.1.bin\" already exists, skipping").await;
}

#[tokio::test]
async fn test_other_rom() {
    assert_skipped(&[
        ("Game A.cue", false),
        ("Game A (Track 1).bin", true),
        ("Game A (Track 2).bin", true),
        ("Game A (Track 3).bin", true),
        ("Game A.1.bin", false),
    ])
    .await;
}

#[tokio::test]
async fn test_track_not_in_the_chd() {
    assert_skipped(&[
        ("Game A.cue", false),
        ("Game A.1.bin", false),
        ("Game A.2.bin", true),
        ("Game A.3.bin", true),
    ])
    .await;
}
