use super::*;
use crate::test_support::{TestEnv, rom_hashes, write_zip};

const FILES: [(&str, &[u8]); 2] = [("1.rom", b"one"), ("2.rom", b"two")];

/// Imports with `flag` a ZIP named "dump" of `entries`, over a library that has `FILES`, and
/// checks that the ZIP is gone and the library's files are not.
async fn import_duplicates(flag: &str, entries: &[(&str, &[u8])]) -> TestEnv {
    // given
    let mut env = library_with_files(&[("Game", &FILES)], &FILES).await;
    let zip_path = env.tmp_directory.join("dump.zip");
    write_zip(&zip_path, entries, zip::CompressionMethod::Stored);

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        flag,
        zip_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert!(!zip_path.exists());
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    for (name, data) in FILES {
        assert_eq!(std::fs::read(system_directory.join(name)).unwrap(), data);
    }
    env
}

/// Checks that the trash holds the ZIP alone, named after its first duplicate.
async fn assert_trashed(mut env: TestEnv) {
    let (_, crc, ..) = rom_hashes(FILES[0].1);
    let trash = env.rom_directory.join("Trash").join("Duplicate");
    let names: Vec<_> = std::fs::read_dir(trash)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, [format!("dump [crc:{crc}].zip").as_str()]);
    assert_eq!(romfiles_on_disk(&mut env).await, 3);
}

#[tokio::test]
async fn test_trash() {
    assert_trashed(import_duplicates("-t", &FILES).await).await;
}

#[tokio::test]
async fn test_trash_with_unknown_file() {
    let entries = [("readme.txt", b"readme".as_slice()), FILES[0]];
    assert_trashed(import_duplicates("-t", &entries).await).await;
}

#[tokio::test]
async fn test_delete() {
    let mut env = import_duplicates("-d", &FILES).await;
    assert_eq!(romfiles_on_disk(&mut env).await, 2);
}

#[tokio::test]
async fn test_delete_with_unknown_file() {
    let entries = [("readme.txt", b"readme".as_slice()), FILES[0]];
    let mut env = import_duplicates("-d", &entries).await;
    assert_eq!(romfiles_on_disk(&mut env).await, 2);
}
