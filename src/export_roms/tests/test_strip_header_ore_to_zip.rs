use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    assert!(env.single_romfile().await.path.ends_with(".ore"));

    let expected_unheadered = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();
    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ZIP",
        "--strip-header",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert_eq!(
        read_zip_entries(&destination.join(EXPORTED_ZIP)),
        vec![(EXPORTED_NES_ROM.to_owned(), expected_unheadered)]
    );
}
