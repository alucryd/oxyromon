use super::*;
use crate::test_support::synthetic_cd;

const TRACKS: [&str; 2] = ["Game (Track 1).bin", "Game (Track 2).bin"];
/// The ORE holds the one whose name comes last, so the update takes the loose
/// one first.
const SHEETS: [&str; 2] = ["Game (2).cue", "Game (1).cue"];

/// The update names the ROMs of the CD `names`, in their order.
async fn assert_kept_when_renamed(names: [&str; 4]) {
    // given
    let roms = synthetic_cd(TRACKS, SHEETS);
    let mut env = library_with_cue_beside_ore(&roms).await;

    // when
    let renamed_roms = renamed_cd(&roms, &names);
    import_cd_dat(&mut env, "20261226", "Game", &renamed_roms).await;

    // then
    assert_cue_sheets_kept(&env, &renamed_roms).await;
    assert_cd_complete(&mut env, &renamed_roms).await;
}

#[tokio::test]
async fn both_sheets_renamed() {
    assert_kept_when_renamed([TRACKS[0], TRACKS[1], "Game (B).cue", "Game (A).cue"]).await;
}

#[tokio::test]
async fn sheets_swapped() {
    assert_kept_when_renamed([TRACKS[0], TRACKS[1], SHEETS[1], SHEETS[0]]).await;
}

/// The tracks renamed too, each sheet has other bytes: the update writes them for
/// the loose one, and the ORE keeps the sheet it had, no longer a ROM's.
#[tokio::test]
async fn tracks_renamed_too() {
    // given
    let roms = synthetic_cd(TRACKS, ["Game (1).cue", "Game (2).cue"]);
    let mut env = library_with_cue_beside_ore(&roms).await;

    // when
    let renamed_roms = renamed_cd(
        &roms,
        &[
            "Renamed (Track 1).bin",
            "Renamed (Track 2).bin",
            "Renamed (1).cue",
            "Renamed (2).cue",
        ],
    );
    import_cd_dat(&mut env, "20261226", "Renamed Game", &renamed_roms).await;

    // then
    assert_cue_sheets_kept(&env, &[&roms[..3], &renamed_roms[3..]].concat()).await;
    let system = env.system().await;
    let missing: Vec<String> = find_roms(&mut env.connection)
        .await
        .into_iter()
        .filter(|rom| rom.romfile_id.is_none())
        .map(|rom| rom.name)
        .collect();
    assert_eq!(missing, ["Renamed (1).cue"]);
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 3);
}
