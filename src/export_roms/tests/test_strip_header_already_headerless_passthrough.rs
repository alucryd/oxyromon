use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = env.system().await;
    let romfile_path = env.fixture(UNHEADERED_FIXTURE).await;
    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        romfile_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let expected_unheadered = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();
    assert_eq!(expected_unheadered.len(), 256);

    let orig_dest = env.tmp_directory.join("orig_dest");
    std::fs::create_dir_all(&orig_dest).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ORIGINAL",
        "--strip-header",
        "-d",
        orig_dest.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(orig_dest.join(EXPORTED_NES_ROM)).unwrap(),
        expected_unheadered
    );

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
    assert_eq!(
        read_zip_entries(&zip_dest.join(EXPORTED_ZIP)),
        vec![(EXPORTED_NES_ROM.to_owned(), expected_unheadered)]
    );
}
