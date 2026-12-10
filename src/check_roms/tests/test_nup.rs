use crate::create_dats::create_dat;
use crate::test_support::TestEnv;
use test_support::nup;
use test_support::switch;

/// A DAT made from `bytes` as a NUP, imported, then the NUP imported and
/// checked: whether it stayed out of the trash.
async fn check(bytes: Vec<u8>) -> bool {
    let mut env = TestEnv::new().await;
    let system_directory = env.tmp_directory.join("Test System");
    std::fs::create_dir(&system_directory).unwrap();
    let path = system_directory.join("game.nup");
    std::fs::write(&path, bytes).unwrap();
    create_dat(
        &mut env.connection,
        &env.progress_bar,
        &system_directory,
        Some(&env.tmp_directory),
        None,
        None,
        Some(&String::from("42")),
        None,
        None,
        || Ok(switch::keys()),
    )
    .await
    .unwrap();
    let dat = env.tmp_directory.join("Test System (42).dat");
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[&path]).await;

    env.run(&["check-roms", "-a"]).await.unwrap();

    !env.single_romfile().await.path.contains("/Trash/")
}

#[tokio::test]
async fn test() {
    assert!(check(nup::game(true)).await);
}

#[tokio::test]
async fn test_corrupt_inside() {
    // the DAT made from the corrupt file matches it, its files don't match
    // their SHA-256
    let mut bytes = nup::game(false);
    let at = bytes.windows(3).position(|w| w == b"dlc").unwrap();
    bytes[at] = b'X';
    assert!(!check(bytes).await);
}
