use super::strip_header_support::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    assert!(env.single_romfile().await.path.ends_with(".zip"));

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

    let expected_unheadered = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();
    assert_eq!(
        std::fs::read(destination.join(EXPORTED_NES_ROM)).unwrap(),
        expected_unheadered
    );
}
