use super::*;
use crate::chd::ToChd;
use crate::common::AsIso;
use crate::test_support::{logiqx_dat, synthetic_bytes};

/// A game held in two CHDs is skipped rather than stopping the run.
#[tokio::test]
async fn test() {
    // given a game of two ISOs, each in a CHD, then one of a CUE/BIN in a single CHD
    let mut env = TestEnv::new().await;
    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir(&staging).unwrap();
    let images = ["Game A (A).iso", "Game A (B).iso"];
    let iso_a = synthetic_bytes(64 * 2048, 11, 1);
    let iso_b = synthetic_bytes(64 * 2048, 11, 2);
    let bin = synthetic_bytes(64 * 2352, 22, 1);
    let cue = b"FILE \"Game B.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n";
    let game_a: [(&str, &[u8]); 2] = [(images[0], &iso_a), (images[1], &iso_b)];
    let game_b: [(&str, &[u8]); 2] = [("Game B.cue", cue), ("Game B.bin", &bin)];
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(
        &dat_path,
        logiqx_dat("Test System", &[("Game A", &game_a), ("Game B", &game_b)]),
    )
    .unwrap();
    for (name, data) in game_a.iter().chain(&game_b) {
        std::fs::write(staging.join(name), data).unwrap();
    }
    for name in images {
        let path = staging.join(name);
        CommonRomfile::from_path(&path)
            .unwrap()
            .as_iso()
            .unwrap()
            .to_chd(&env.progress_bar, &staging, &[], &None, None)
            .await
            .unwrap();
        std::fs::remove_file(&path).unwrap();
    }
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[&staging]).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let chds = env.romfiles().await;
    let chds = chds.iter().filter(|romfile| romfile.path.ends_with(".chd"));
    assert_eq!(chds.count(), 3);
    let destination = env.tmp_directory.join("export");
    std::fs::create_dir(&destination).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&[
        "export-roms",
        "-s",
        "Test System",
        "-f",
        "ISO",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    let output = term.contents();
    assert!(output.contains("Multiple CHDs found, skipping"), "{output}");
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from(["Game B.iso".to_owned()])
    );
}
