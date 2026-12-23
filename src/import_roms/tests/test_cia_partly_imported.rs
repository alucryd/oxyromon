use super::*;
use crate::test_support::TestEnv;

/// Imports with `flag` a CIA into a library that has its content and whose DAT lists no CRC, so
/// that this hash matches nothing: checks that the CIA, which holds the only copy of its TMD,
/// stays.
async fn assert_cia_kept(flag: &str) {
    // given
    let mut env = TestEnv::new().await;
    let dat = std::fs::read_to_string(env.fixture_source("Test System (20231024) (CIA).dat"))
        .unwrap()
        .replace(" crc=\"062ee486\"", "")
        .replace(" crc=\"db775b78\"", "");
    let dat_path = env.tmp_directory.join("Test System.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let cia_path = env.fixture("Test Game (USA, Europe).cia").await;
    let content_path =
        cia::extract_files_from_cia(&env.progress_bar, &cia_path, &env.tmp_directory)
            .await
            .unwrap()
            .remove(0);
    env.import_roms(&[&content_path]).await;
    assert_eq!(env.romfiles().await.len(), 1);

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        flag,
        cia_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert!(cia_path.is_file());
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 1);
}

#[tokio::test]
async fn test_trash() {
    assert_cia_kept("-t").await;
}

#[tokio::test]
async fn test_delete() {
    assert_cia_kept("-d").await;
}
