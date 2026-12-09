use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    env.run(&["convert-roms", "-f", "7Z", "-a"]).await.unwrap();
    let romfile = env.single_romfile().await;
    let library_7z = env.romfile_path(&romfile);

    let expected_headered = std::fs::read(env.fixture_source(HEADERED_FIXTURE)).unwrap();
    let expected_unheadered = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();

    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "7Z",
        "--strip-header",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert_eq!(
        read_sevenzip_entries(
            &destination.join(EXPORTED_7Z),
            &env.tmp_directory.join("extract_exported_7z"),
        )
        .await,
        vec![(EXPORTED_NES_ROM.to_owned(), expected_unheadered)]
    );
    assert_eq!(
        read_sevenzip_entries(&library_7z, &env.tmp_directory.join("extract_library_7z")).await,
        vec![(EXPORTED_NES_ROM.to_owned(), expected_headered)]
    );
}
