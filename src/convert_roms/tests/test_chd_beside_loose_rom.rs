use super::*;
use crate::test_support::{RecordingTerm, TestEnv, snapshot};

const WARNING: &str = "ROMs beside the CHD, skipping";

/// Converts to ZIP and 7Z, checking the library is left as it was; returns what
/// was printed.
async fn assert_not_archived(env: &mut TestEnv) -> Vec<String> {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let before = snapshot(&system_directory);
    let romfiles = env.romfiles().await.len();
    let mut outputs = Vec::new();
    for format in ["ZIP", "7Z"] {
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();
        assert_eq!(snapshot(&system_directory), before, "{format}");
        assert_eq!(env.romfiles().await.len(), romfiles, "{format}");
        outputs.push(term.contents());
    }
    outputs
}

#[tokio::test]
async fn test_cue_bin() {
    // given a CUE/BIN game's CHD, its sheet and another ROM beside it
    let (mut env, system_directory) = cue_bin_chd_and_extra_rom().await;

    // when, then it is not split between an archive and that ROM
    for output in assert_not_archived(&mut env).await {
        assert!(output.contains(WARNING), "{output}");
    }

    // and its original files are extracted beside it
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    assert_eq!(env.romfiles().await.len(), 4);
    assert_eq!(dir_entry_names(&system_directory).len(), 4);
}

#[tokio::test]
async fn test_iso() {
    // given a game of two ISOs, the second already in a CHD
    let mut env = TestEnv::new().await;
    let system = env.import_iso_and_chd_game().await;

    // when, then it is not split between an archive and its loose ISO
    for output in assert_not_archived(&mut env).await {
        assert!(output.contains(WARNING), "{output}");
    }

    // and the ISO in the CHD is extracted beside it
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    assert_eq!(
        dir_entry_names(&env.system_directory(&system).await),
        ["Two Images (A).iso", "Two Images (B).iso"]
            .map(str::to_owned)
            .into()
    );
}

#[tokio::test]
async fn test_arcade() {
    // given an arcade game of a disk and a ROM in its ZIP
    let mut env = TestEnv::with_dat("Test System (20241230) (MAME Mixed).dat").await;
    let rom_path = env.fixture("Test Game (USA, Europe).rom").await;
    let chd_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    env.import_roms(&[&rom_path, &chd_path]).await;
    env.run(&["rebuild-roms", "-a", "-m", "MERGED"])
        .await
        .unwrap();
    assert_eq!(env.romfiles().await.len(), 2);

    // when, then it is left as it is without a word
    for output in assert_not_archived(&mut env).await {
        assert!(!output.contains("skipping"), "{output}");
    }
}
