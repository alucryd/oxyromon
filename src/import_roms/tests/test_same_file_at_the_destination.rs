use super::*;
use crate::test_support::{DAT, TestEnv, write_zip};

const NAME: &str = "Test Game (USA, Europe).rom";

/// A ROM in `file`, to import, and at its place in the library a file with the
/// same bytes that the database does not know, as an import cut short leaves
/// one: the paths of both.
async fn rom_and_its_copy(file: &str) -> (TestEnv, PathBuf, PathBuf) {
    let mut env = TestEnv::with_dat(DAT).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    std::fs::create_dir_all(&system_directory).unwrap();
    let place = env.fixture_into(&system_directory, NAME).await;
    let path = env.tmp_directory.join(file);
    if file.ends_with(".zip") {
        // with a file no DAT lists beside it, the ROM is extracted
        let rom = std::fs::read(&place).unwrap();
        write_zip(
            &path,
            &[(NAME, &rom), ("readme.txt", b"not a ROM")],
            zip::CompressionMethod::Stored,
        );
    } else {
        std::fs::copy(&place, &path).unwrap();
    }
    (env, path, place)
}

async fn assert_imported(env: &mut TestEnv, place: &Path) {
    let romfile = env.single_romfile().await;
    assert_eq!(env.romfile_path(&romfile), place);
    assert_eq!(
        std::fs::read(place).unwrap(),
        std::fs::read(env.fixture_source(NAME)).unwrap()
    );
    let system = env.system().await;
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 1);
}

#[tokio::test]
async fn loose() {
    // given
    let (mut env, path, place) = rom_and_its_copy(NAME).await;

    // when
    env.import_roms(&[&path]).await;

    // then
    assert_imported(&mut env, &place).await;
    assert!(!path.exists());
}

#[tokio::test]
async fn extracted() {
    // given
    let (mut env, path, place) = rom_and_its_copy("Some Name.zip").await;

    // when
    env.import_roms(&[&path]).await;

    // then
    assert_imported(&mut env, &place).await;
    assert!(path.is_file());
}

/// Written into the file there, an extraction cut short would leave a part of
/// the ROM, which the next import would then not replace.
#[cfg(unix)]
#[tokio::test]
async fn extracted_beside_it_first() {
    use std::os::unix::fs::MetadataExt;

    // given
    let (mut env, path, place) = rom_and_its_copy("Some Name.zip").await;
    let inode = std::fs::metadata(&place).unwrap().ino();

    // when
    env.import_roms(&[&path]).await;

    // then
    assert_imported(&mut env, &place).await;
    assert_ne!(std::fs::metadata(&place).unwrap().ino(), inode);
}
