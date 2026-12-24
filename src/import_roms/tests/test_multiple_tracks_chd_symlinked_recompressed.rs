use super::*;
use crate::test_support::{DAT, TestEnv, WUD_DAT};

/// Imports a CD's CHD kept outside the library through a symlink of another
/// name, kept at `link` in its system's directory, then gives its row a size
/// that is not the file's, as when it is recompressed outside oxyROMon.
async fn assert_kept(link: &str, flags: &[&str]) {
    // given
    let mut env = TestEnv::with_dat(DAT).await;
    let system = env.system().await;
    env.import_dats(&[WUD_DAT]).await;
    env.import_dat_replacing(DAT, &[("<name>Test System<", "<name>Other System<")])
        .await;
    let store = env.sibling_directory("store");
    let chd_path = store.join("another name.chd");
    std::fs::copy(
        env.fixture_source("Test Game (USA, Europe) (Multiple Tracks).chd"),
        &chd_path,
    )
    .unwrap();
    std::os::unix::fs::symlink(&chd_path, env.tmp_directory.join("link.chd")).unwrap();
    let tmp_directory = env.tmp_directory.clone();
    env.run(&[
        "import-roms",
        "-s",
        "Test System",
        tmp_directory.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let romfile = env.single_romfile().await;
    let imported = env.romfile_path(&romfile);
    assert!(imported.is_symlink());
    let link = env.system_directory(&system).await.join(link);
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::fs::rename(&imported, &link).unwrap();
    let path = env.stored_path(&link);
    update_romfile(
        &mut env.connection,
        romfile.id,
        &path,
        u64::try_from(romfile.size).unwrap() + 1,
        romfile.system_id,
    )
    .await
    .unwrap();

    // when the CHD is imported again, then it stays
    env.assert_import_keeps_library(flags, &store).await;
    assert!(chd_path.is_file(), "{flags:?}");
    assert_eq!(std::fs::read_link(&link).unwrap(), chd_path);
}

const LINK: &str = "Test Game (USA, Europe) (CUE BIN).chd";

/// Into its own system, where it would be moved to its game's place.
#[tokio::test]
async fn test_same_system() {
    for flags in [&["-f"][..], &["-f", "-d"], &["-d"]] {
        let flags = [&["-s", "Test System"], flags].concat();
        assert_kept(LINK, &flags).await;
        assert_kept(&format!("Folder/{LINK}"), &flags).await;
    }
}

/// Into another system that lists its tracks, whose game would take it.
#[tokio::test]
async fn test_system_listing_it() {
    assert_kept(LINK, &["-s", "Other System"]).await;
}

/// Into a system whose DAT does not list it.
#[tokio::test]
async fn test_system_not_listing_it() {
    for flag in ["-t", "-d"] {
        assert_kept(LINK, &["-s", "Test System (WUD)", flag]).await;
    }
}

/// Only the CHDs whose ROMs have the sizes of a file's contents are compared
/// with it, all of them when these sizes are unknown.
#[tokio::test]
async fn test_compared_by_contents() {
    // given
    let mut env = TestEnv::with_dat(DAT).await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    env.import_roms(&[&chd_path]).await;
    let romfile = env.single_romfile().await;
    let roms = find_roms_by_romfile_id(&mut env.connection, romfile.id).await;
    assert!(roms.len() > 1);

    // when, then
    for rom in &roms {
        let size = u64::try_from(rom.size).unwrap();
        let romfiles = find_linked_chd_romfiles(&mut env.connection, &[1, size]).await;
        assert_eq!(romfiles.len(), 1);
    }
    assert!(
        find_linked_chd_romfiles(&mut env.connection, &[1])
            .await
            .is_empty()
    );
    assert_eq!(
        find_linked_chd_romfiles(&mut env.connection, &[])
            .await
            .len(),
        1
    );
}
