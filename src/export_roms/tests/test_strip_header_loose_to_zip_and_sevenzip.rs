use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    let expected_unheadered = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();

    let zip_dest = env.tmp_directory.join("zip_dest");
    std::fs::create_dir_all(&zip_dest).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ZIP",
        "--strip-header",
        "-d",
        zip_dest.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let zip_entries = read_zip_entries(&zip_dest.join(EXPORTED_ZIP));
    assert_eq!(
        zip_entries,
        vec![(EXPORTED_NES_ROM.to_owned(), expected_unheadered.clone())]
    );

    let sevenzip_dest = env.tmp_directory.join("7z_dest");
    std::fs::create_dir_all(&sevenzip_dest).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "7Z",
        "--strip-header",
        "-d",
        sevenzip_dest.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let sevenzip_entries = read_sevenzip_entries(
        &sevenzip_dest.join(EXPORTED_7Z),
        &env.tmp_directory.join("extract_7z"),
    )
    .await;
    assert_eq!(
        sevenzip_entries,
        vec![(EXPORTED_NES_ROM.to_owned(), expected_unheadered)]
    );
}
