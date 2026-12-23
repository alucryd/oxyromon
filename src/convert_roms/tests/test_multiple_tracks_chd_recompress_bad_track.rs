use super::*;
use crate::test_support::{DAT, RecordingTerm, TestEnv, snapshot};

#[tokio::test]
async fn test() {
    // given a CHD whose second track is not its game's
    let mut env = TestEnv::with_dat(DAT).await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let cue_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).cue")
        .await;
    let mut bin_romfiles = Vec::new();
    for track in ["Track 01", "Track 02"] {
        let name = format!("Test Game (USA, Europe) (CUE BIN) ({track}).bin");
        let bin_path = env.fixture(&name).await;
        bin_romfiles.push(CommonRomfile::from_path(&bin_path).unwrap());
    }
    env.corrupt(&bin_romfiles[1].path).await;
    let bad_directory = env.sibling_directory("bad");
    let bad_chd = CommonRomfile::from_path(&cue_path)
        .unwrap()
        .as_cue_bin(bin_romfiles)
        .unwrap()
        .to_chd(&env.progress_bar, &bad_directory, &[], &None, None)
        .await
        .unwrap();
    env.import_roms(&[&chd_path, &cue_path]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    std::fs::rename(
        &bad_chd.romfile.path,
        system_directory.join("Test Game (USA, Europe) (CUE BIN).chd"),
    )
    .unwrap();
    let files = snapshot(&system_directory);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", "CHD", "-r", "-a"])
        .await
        .unwrap();

    // then the new CHD fails its check, and the game keeps the one it had
    let output = term.contents();
    assert!(
        output.contains("Integrity check failed, reverting conversion"),
        "{output}"
    );
    assert_eq!(snapshot(&system_directory), files);
}
