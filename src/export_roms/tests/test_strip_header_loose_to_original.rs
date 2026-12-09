use super::strip_header_support::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;

    let library_romfile = env.single_romfile().await;
    let library_path = env.romfile_path(&library_romfile);
    let expected_headered = std::fs::read(env.fixture_source(HEADERED_FIXTURE)).unwrap();
    let expected_unheadered = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();
    assert_eq!(std::fs::read(&library_path).unwrap(), expected_headered);
    assert_eq!(expected_headered.len(), 272);
    assert_eq!(expected_unheadered.len(), 256);

    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ORIGINAL",
        "--strip-header",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let exported = destination.join(EXPORTED_NES_ROM);
    assert!(exported.is_file());
    assert!(
        term.contents().contains("Exporting to"),
        "{}",
        term.contents()
    );
    assert_eq!(std::fs::read(&exported).unwrap(), expected_unheadered);
    assert_eq!(std::fs::read(&library_path).unwrap(), expected_headered);

    let mut headerless_env = TestEnv::with_dat("Test System (20210401).dat").await;
    let headerless_system = headerless_env.system().await;
    headerless_env.import_roms(&[exported.as_path()]).await;
    assert_eq!(
        headerless_env
            .roms_with_romfiles(&headerless_system)
            .await
            .len(),
        1
    );
}
