use super::patch_support::*;
use crate::test_support::{DAT, TestEnv};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(DAT).await;
    let cue = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).cue")
        .await;
    let chd = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    env.import_roms(&[&cue, &chd]).await;
    let system = env.system().await;
    let track = env
        .roms_with_romfiles(&system)
        .await
        .into_iter()
        .find(|rom| rom.name.ends_with("(Track 02).bin"))
        .unwrap();
    // made for another ROM, so it fails on the track
    let bps = env.fixture(BPS).await;
    import_patch(&mut env, track.id, &bps).await;

    let destination = export(&mut env, &system.name, "ORIGINAL", "destination").await;

    // neither the other track nor the sheet, which would look like a whole disc
    assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 0);
}
