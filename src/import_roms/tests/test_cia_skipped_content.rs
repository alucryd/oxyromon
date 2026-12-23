use super::*;
use crate::test_support::TestEnv;

/// Imports with `flag` a CIA whose content the games of two systems list, which is skipped, and
/// whose TMD none does: checks that the CIA stays.
async fn assert_cia_kept(flag: &str) {
    // given
    let mut env = TestEnv::new().await;
    let dat = std::fs::read_to_string(env.fixture_source("Test System (20231024) (CIA).dat"))
        .unwrap()
        .replace("size=\"4660\"", "size=\"1\"");
    for system_name in ["System One", "System Two"] {
        let dat_path = env.tmp_directory.join(format!("{system_name}.dat"));
        std::fs::write(&dat_path, dat.replace("Test System (CIA)", system_name)).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }
    let cia_path = env.fixture("Test Game (USA, Europe).cia").await;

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
    assert!(romfiles_on_disk(&mut env).await.is_empty());
}

#[tokio::test]
async fn test_trash() {
    assert_cia_kept("-t").await;
}

#[tokio::test]
async fn test_delete() {
    assert_cia_kept("-d").await;
}
