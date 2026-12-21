use super::*;
use crate::test_support::{RecordingTerm, TestEnv, rom_entry};

#[tokio::test]
async fn test() {
    for args in [
        &["import-roms", "-u", "skip"][..],
        &["import-roms", "-u", "skip", "-t"],
        &["import-roms", "-u", "skip", "-d"],
    ] {
        // given two GDI games that list an empty file, the first in the library
        let mut env = TestEnv::new().await;
        let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks());
        let dat = std::fs::read_to_string(&set.dat_path).unwrap();
        let empty_rom = rom_entry("empty.txt", b"");
        std::fs::write(
            &set.dat_path,
            dat.replace("\t</game>", &format!("{empty_rom}\t</game>")),
        )
        .unwrap();
        env.run(&["import-dats", set.dat_path.to_str().unwrap()])
            .await
            .unwrap();
        let folder = &set.games[0].folder;
        std::fs::write(folder.join("empty.txt"), b"").unwrap();
        env.run(&["import-roms", "-u", "skip", folder.to_str().unwrap()])
            .await
            .unwrap();
        let before = romfiles_on_disk(&mut env).await;
        assert_eq!(before.len(), 6);

        // when the library is imported
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        let library = env.rom_directory.to_str().unwrap().to_owned();
        env.run(&[args, &[library.as_str()]].concat())
            .await
            .unwrap();

        // then the empty file stays, skipped as the others are
        assert_eq!(romfiles_on_disk(&mut env).await, before, "{args:?}");
        let output = term.contents();
        assert_eq!(
            output.matches("Already in database").count(),
            before.len(),
            "{args:?}: {output}"
        );
    }
}
