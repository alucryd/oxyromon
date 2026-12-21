use super::*;
use crate::test_support::{RecordingTerm, snapshot};

#[tokio::test]
async fn test() {
    // given a CUE/BIN game's CHD, its sheet and another ROM beside it
    let (mut env, system_directory) = cue_bin_chd_and_extra_rom().await;
    let before = snapshot(&system_directory);

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

    // then the game is skipped and left as it was, an ORE holding no such ROM
    let output = term.contents();
    assert!(
        output.contains("ROMs beside the CHD and its CUE file, skipping"),
        "{output}"
    );
    assert_eq!(snapshot(&system_directory), before);
    assert_eq!(env.romfiles().await.len(), 3);
}
