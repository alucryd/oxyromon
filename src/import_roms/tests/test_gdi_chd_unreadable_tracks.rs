use super::*;
use crate::test_support::{RecordingTerm, TestEnv, dir_entry_names};

#[tokio::test]
async fn test() {
    // given a CHD that extracts to CUE/BIN, whose track 4 is then not the DAT's, but not to GDI
    let (staged, game) = TestEnv::with_damaged_gdi_chd(false).await;
    let mut env = TestEnv::new().await;
    let dat_path = staged.tmp_directory.join("Sega - Dreamcast.dat");
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let dump = env.tmp_directory.join("dump.chd");
    std::fs::copy(&game.chd_path, &dump).unwrap();
    let sheet = env.tmp_directory.join("disc.gdi");
    std::fs::copy(&game.gdi_path, &sheet).unwrap();
    let names = dir_entry_names(&env.tmp_directory);

    for flag in ["-t", "-d"] {
        // when the sheet is imported after it
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        let paths = [&dump, &sheet].map(|path| path.to_str().unwrap());
        env.run(&["import-roms", "-u", "skip", flag, paths[0], paths[1]])
            .await
            .unwrap();

        // then the CHD stays, and the run went on to the sheet
        let output = term.contents();
        assert!(
            output.contains("Its GDI tracks can't be read, leaving it"),
            "{output}"
        );
        assert!(dump.is_file());
        assert!(dir_entry_names(&env.tmp_directory).is_subset(&names));
        assert_eq!(romfiles_on_disk(&mut env).await, 1);
        std::fs::copy(&game.gdi_path, &sheet).unwrap();
    }
}
