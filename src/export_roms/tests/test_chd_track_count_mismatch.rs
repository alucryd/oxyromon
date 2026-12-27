use crate::test_support::{RecordingTerm, TestEnv, synthetic_bytes};

/// The DAT lists the whole disc as one BIN, which a CHD splits into its
/// tracks: exporting them would name the first after the whole disc.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir(&staging).unwrap();
    let mut sheet = String::from("FILE \"Game.bin\" BINARY\n");
    for (number, start) in [(1, "00:00:00"), (2, "00:01:00")] {
        sheet += &format!("  TRACK {number:02} MODE1/2352\n    INDEX 01 {start}\n");
    }
    let bin = synthetic_bytes(2 * 75 * 2352, b'A', 0);
    let roms = [("Game.cue", sheet.as_bytes()), ("Game.bin", &bin[..])];
    for (name, data) in roms {
        std::fs::write(staging.join(name), data).unwrap();
    }
    env.import_games_dat("Sega - Dreamcast", "1", &[("Game", &roms)])
        .await;
    env.import_roms(&[&staging]).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    for format in ["ORIGINAL", "ZIP"] {
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        let destination = env.tmp_directory.join(format);
        std::fs::create_dir(&destination).unwrap();

        // when
        env.run(&[
            "export-roms",
            "-s",
            "Sega - Dreamcast",
            "-f",
            format,
            "-d",
            destination.to_str().unwrap(),
        ])
        .await
        .unwrap();

        // then
        let output = term.contents();
        assert!(output.contains("holds 2 tracks for 1 ROMs"), "{output}");
        assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 0);
    }
}
