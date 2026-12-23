use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given an imported file that is now empty
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;
    let romfile = env.single_romfile().await;
    env.truncate(&env.romfile_path(&romfile), 0).await;
    let library = env.rom_directory.clone();

    // when the library is imported again, then it is left for check-roms
    for flags in [&[][..], &["-f"]] {
        env.assert_import_keeps_library(flags, &library).await;
    }

    // and an empty file no ROM uses is still deleted
    let empty_path = env.tmp_directory.join("empty.rom");
    std::fs::write(&empty_path, b"").unwrap();
    env.import_roms(&[&empty_path]).await;
    assert!(!empty_path.exists());
}

/// No row can store a name that is not valid UTF-8, so an empty file with one is
/// deleted as any other the library doesn't use.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn name_not_utf8() {
    use std::os::unix::ffi::OsStrExt;

    // given such a file beside an imported one
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let rom = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom]).await;
    let romfile = env.single_romfile().await;
    let path = env.romfile_path(&romfile);
    let bad_path = path.with_file_name(std::ffi::OsStr::from_bytes(b"\xff\xfe.rom"));
    std::fs::write(&bad_path, b"").unwrap();

    // when the library is imported again
    let library = env.rom_directory.clone();
    env.import_roms(&[&library]).await;

    // then only the file no row leads to is gone
    assert!(!bad_path.exists());
    assert!(path.is_file());
    assert_eq!(env.single_romfile().await.path, romfile.path);
}
