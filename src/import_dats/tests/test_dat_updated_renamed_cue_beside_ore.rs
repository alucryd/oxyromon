use super::*;
use crate::test_support::synthetic_cd;

/// The ROMs of the ORE are not listed one after the other: the loose cue sheet
/// comes between the ORE's and the tracks.
#[tokio::test]
async fn test() {
    // given
    let roms = synthetic_cd(
        ["Game (Track 1).bin", "Game (Track 2).bin"],
        ["Game (1).cue", "Game (2).cue"],
    );
    let mut env = library_with_cue_beside_ore(&roms).await;

    // when
    import_cd_dat(&mut env, "20261226", "Renamed Game", &roms).await;

    // then
    let games = find_games(&mut env.connection).await;
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].name, "Renamed Game");
    assert_eq!(games[0].completion, Completion::Full as i64);
    assert_cue_sheets_kept(&env, &roms).await;
    assert_cd_complete(&mut env, &roms).await;
}
