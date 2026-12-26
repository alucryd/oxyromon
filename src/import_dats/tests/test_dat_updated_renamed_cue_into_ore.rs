use super::*;
use crate::test_support::{synthetic_cd, write_cd_ore};

const TRACKS: [&str; 2] = ["Game (Track 1).bin", "Game (Track 2).bin"];

/// Updates the DAT to one that renames the tracks of `roms` and lists its last
/// cue sheet alone, the loose one, and asserts that the ORE then holds that sheet.
async fn assert_sheet_goes_into_ore(env: &mut TestEnv, roms: &CdRoms<'_>) {
    // when
    let renamed_roms = renamed_cd(
        roms,
        &[
            "Renamed (Track 1).bin",
            "Renamed (Track 2).bin",
            "Renamed.cue",
        ],
    );
    import_cd_dat(env, "20261226", "Renamed Game", &renamed_roms).await;

    // then
    let ore_romfile = env.single_romfile().await;
    assert!(ore_romfile.path.ends_with("/Renamed Game.ore"));
    assert_cue_sheets_kept(env, &renamed_roms).await;
    assert_cd_complete(env, &renamed_roms).await;
}

/// The ORE's sheet never was a ROM's: `check-roms` puts an ORE whose sheet names
/// other tracks than the DAT's in the trash.
#[tokio::test]
async fn ore_of_a_dump_sheet() {
    // given
    let roms = synthetic_cd(TRACKS, ["Game.cue", "dump.cue"]);
    let mut env = TestEnv::new().await;
    import_cd_dat(&mut env, "20261225", "Game", &roms[..3]).await;
    let loose = env.sibling_directory("loose");
    std::fs::write(loose.join(roms[2].0), &roms[2].1).unwrap();
    env.import_roms(&[&loose]).await;
    let dump = env.sibling_directory("dump");
    for index in [0, 1, 3] {
        std::fs::write(dump.join(roms[index].0), &roms[index].1).unwrap();
    }
    let ore_path = env.tmp_directory.join("Game.ore");
    write_cd_ore(&dump.join(roms[3].0), &ore_path);
    env.import_roms(&[&ore_path]).await;
    assert_eq!(env.romfiles().await.len(), 2);

    assert_sheet_goes_into_ore(&mut env, &roms[..3]).await;
}

/// The ORE's sheet was a ROM's, which the update drops.
#[tokio::test]
async fn held_sheet_dropped() {
    let roms = synthetic_cd(TRACKS, ["Game (1).cue", "Game (2).cue"]);
    let mut env = library_with_cue_beside_ore(&roms).await;

    assert_sheet_goes_into_ore(&mut env, &[&roms[..2], &roms[3..]].concat()).await;
}
