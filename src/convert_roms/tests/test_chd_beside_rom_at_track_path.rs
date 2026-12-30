use super::*;

/// A loose ROM has the name the CHD's first track is extracted under, before the
/// track gets its own: neither is in the other's way.
#[tokio::test]
async fn test_other_rom() {
    // given
    let roms = [
        ("Game A.cue", false),
        ("Game A (Track 1).bin", true),
        ("Game A (Track 2).bin", true),
        ("Game A (Track 3).bin", true),
        ("Game A.1.bin", false),
    ];
    let mut env = TestEnv::with_games_in_chds(&roms).await;
    let other = game_state(&mut env, "Game A.1.bin").await;

    // when
    convert_game_b(&mut env, "ORIGINAL", &[]).await;

    // then
    let (files, _) = game_state(&mut env, "Game A").await;
    let mut names = roms.map(|(name, _)| name);
    names.sort();
    assert!(
        files
            .iter()
            .map(|(path, ..)| path.file_name().unwrap())
            .eq(names)
    );
    assert_eq!(game_state(&mut env, "Game A.1.bin").await, other);
    assert_all_complete(&mut env).await;
}

/// The first track has the name the second is extracted under.
#[tokio::test]
async fn test_track_not_in_the_chd() {
    let roms = [
        ("Game A.cue", false),
        ("Game A.1.bin", false),
        ("Game A.2.bin", true),
        ("Game A.3.bin", true),
    ];
    let warning = "\"Game A.2.bin\" is the name another track of";
    assert_game_a_skipped(&roms, "ORIGINAL", warning).await;
}
