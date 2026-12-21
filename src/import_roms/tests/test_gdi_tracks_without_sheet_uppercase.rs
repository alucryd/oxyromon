use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    // given a GDI set in its folder in the library, its sheet missing and a track's name in
    // another case than the DAT's: on a case-insensitive filesystem, the track itself has its
    // place already
    let mut env = TestEnv::new().await;
    let (folder, game_directory) = gdi_set_in_library(&mut env).await;
    std::fs::remove_file(game_directory.join("disc.gdi")).unwrap();
    std::fs::rename(
        game_directory.join("track01.bin"),
        game_directory.join("TRACK01.BIN"),
    )
    .unwrap();

    // when
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let library = env.rom_directory.to_str().unwrap().to_owned();
    env.run(&["import-roms", "-u", "skip", &library])
        .await
        .unwrap();

    // then the track takes the DAT's name
    let output = term.contents();
    assert!(!output.contains("already exists"), "{output}");
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 4);
    assert_eq!(
        file_names(&game_directory),
        ["IP.BIN", "track01.bin", "track02.raw", "track03.bin"]
    );
    assert!(
        std::fs::read(game_directory.join("track01.bin")).unwrap()
            == std::fs::read(folder.join("track01.bin")).unwrap()
    );
}
