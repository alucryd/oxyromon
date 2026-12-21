use super::*;
use crate::test_support::rom_entry;

const WARNING: &str = "ROMs beside the CHD, skipping";

#[tokio::test]
async fn test_cue_bin() {
    // given a CUE/BIN game's CHD whose DAT lists a ROM beside the sheet and the tracks, and
    // another game
    let mut env = TestEnv::new().await;
    let extra = b"extra";
    let dat = std::fs::read_to_string(env.fixture_source("Test System (20200721).dat")).unwrap();
    let start = dat
        .find("\t<game name=\"Test Game (USA, Europe) (CUE BIN)\">")
        .unwrap();
    let end = start + dat[start..].find("\t</game>").unwrap();
    let dat_path = env.tmp_directory.join("Test System.dat");
    let (before, after) = dat.split_at(end);
    let entry = rom_entry("extra.rom", extra);
    std::fs::write(&dat_path, [before, &entry, after].concat()).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let cue_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).cue")
        .await;
    let extra_path = env.tmp_directory.join("extra.rom");
    std::fs::write(&extra_path, extra).unwrap();
    let other_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&chd_path, &cue_path, &extra_path, &other_path])
        .await;
    assert_eq!(env.romfiles().await.len(), 4);

    for (format, expected) in [
        ("ORIGINAL", "Test Game (USA, Europe).rom"),
        ("ZIP", "Test Game (USA, Europe).zip"),
        ("7Z", "Test Game (USA, Europe).7z"),
    ] {
        // when
        let (destination, output) = export_system(&mut env, format).await;

        // then the game is skipped, and the other exported
        assert_eq!(
            dir_entry_names(&destination),
            HashSet::from([expected.to_owned()]),
            "{format}"
        );
        assert!(output.contains(WARNING), "{format}: {output}");
    }
}

#[tokio::test]
async fn test_iso() {
    // given a game of two ISOs, the second already in a CHD
    let mut env = TestEnv::new().await;
    env.import_iso_and_chd_game().await;

    for format in ["ORIGINAL", "ZIP", "7Z"] {
        // when
        let (destination, output) = export_system(&mut env, format).await;

        // then it is not exported without its loose ISO
        assert_eq!(dir_entry_names(&destination), HashSet::new(), "{format}");
        assert!(output.contains(WARNING), "{format}: {output}");
    }
}

#[tokio::test]
async fn test_arcade() {
    // given an arcade game of a loose ROM and a disk
    let mut env = TestEnv::with_dat("Test System (20241230) (MAME Mixed).dat").await;
    let rom_path = env.fixture("Test Game (USA, Europe).rom").await;
    let chd_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    env.import_roms(&[&rom_path, &chd_path]).await;
    assert_eq!(env.romfiles().await.len(), 2);

    for format in ["ORIGINAL", "ZIP"] {
        // when
        let (destination, output) = export_system(&mut env, format).await;

        // then it is not exported without its loose ROM
        assert_eq!(dir_entry_names(&destination), HashSet::new(), "{format}");
        assert!(output.contains(WARNING), "{format}: {output}");
    }
}
