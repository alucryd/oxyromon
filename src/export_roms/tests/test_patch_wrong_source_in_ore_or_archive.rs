use super::patch_support::*;
use super::strip_header_support::*;
use crate::test_support::{RecordingTerm, TestEnv};

/// A game whose patch fails is left out whatever holds its ROM.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    let rom_id = env.roms_with_romfiles(&system).await[0].id;
    // the first BPS is for the ROM without its header, and the second gets
    // the first's output
    for name in ["first.bps", "second.bps"] {
        let bps = env.tmp_directory.join(name);
        std::fs::copy(env.fixture_source(BPS), &bps).unwrap();
        import_patch(&mut env, rom_id, &bps).await;
    }

    for held_in in ["ZIP", "ORE"] {
        env.run(&["convert-roms", "-s", &system.name, "-f", held_in, "-a"])
            .await
            .unwrap();
        let extension = held_in.to_lowercase();
        let romfiles = env.romfiles().await;
        assert!(
            romfiles.iter().any(|file| file.path.ends_with(&extension)),
            "not converted to {held_in}"
        );
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        let exported = export(&mut env, &system.name, "7Z", held_in).await;

        assert_eq!(std::fs::read_dir(&exported).unwrap().count(), 0);
        let output = term.contents();
        assert!(output.contains("Failed to patch"), "{output}");
    }
}
