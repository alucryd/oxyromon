use super::*;
use crate::test_support::{DAT, TestEnv};

#[tokio::test]
async fn the_delta_uses_the_selected_chd_track() {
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
    let ips = env.fixture("Test Game (USA, Europe).ips").await;
    env.run(&[
        "import-patches",
        ips.to_str().unwrap(),
        "--rom",
        &track.id.to_string(),
    ])
    .await
    .unwrap();
    let patch = find_patches_by_rom_id(&mut env.connection, track.id).await[0].romfile_id;
    let files = find_romfiles_by_parent_id(&mut env.connection, patch).await;
    assert_eq!(files.len(), 1);
    let bytes = std::fs::read(env.rom_directory.join(&files[0].path)).unwrap();
    let sha1: String = bytes[16..36].iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(sha1, track.sha1.unwrap());
}
