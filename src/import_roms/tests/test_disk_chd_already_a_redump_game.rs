use super::*;
use crate::test_support::{TestEnv, chd_sha1};

/// How the CHD of the Redump system, imported again, is reached.
#[derive(Clone, Copy, Debug)]
enum Reached {
    /// Under the system's own `ROM_DIRECTORY`
    OwnRomDirectory,
    /// Through the symlink the system's folder is
    #[cfg(unix)]
    SymlinkedFolder,
    /// In a folder of its own, its place holding a symlink to it of another name
    #[cfg(unix)]
    SymlinkedFile,
    /// Under the path its row has, `-f` importing it all the same
    Forced,
}

#[tokio::test]
async fn test() {
    for (dat, fixture) in [
        (
            "Test System (20200721).dat",
            "Test Game (USA, Europe) (ISO).chd",
        ),
        (
            "Test System (20200721).dat",
            "Test Game (USA, Europe) (Multiple Tracks).chd",
        ),
        (
            "Test System (20261209) (HD).dat",
            "Test Game (USA, Europe) (RDSK).chd",
        ),
    ] {
        for reached in [
            Reached::OwnRomDirectory,
            #[cfg(unix)]
            Reached::SymlinkedFolder,
            #[cfg(unix)]
            Reached::SymlinkedFile,
            Reached::Forced,
        ] {
            assert_redump_chd_stays(dat, fixture, reached, false).await;
            // a CD's row holds nothing else that its file under another name has
            #[cfg(unix)]
            if matches!(reached, Reached::SymlinkedFile) && fixture.contains("Tracks") {
                continue;
            }
            assert_redump_chd_stays(dat, fixture, reached, true).await;
        }
    }
}

/// `resized`: the size its row has is no longer its file's, as when the CHD is
/// recompressed outside oxyROMon.
async fn assert_redump_chd_stays(dat: &str, fixture: &str, reached: Reached, resized: bool) {
    // given a Redump game's CHD, imported, that a MAME DAT imported later lists
    // as a disk
    let mut env = TestEnv::with_dat(dat).await;
    let redump = env.system().await;
    match reached {
        Reached::OwnRomDirectory => {
            let rom_directory = env.sibling_directory("elsewhere");
            env.set_system_rom_directory(&redump, &rom_directory).await;
        }
        #[cfg(unix)]
        Reached::SymlinkedFolder => {
            let library = env.sibling_directory("library");
            let system_directory = env.system_directory(&redump).await;
            std::os::unix::fs::symlink(library, system_directory).unwrap();
        }
        #[cfg(unix)]
        Reached::SymlinkedFile => {}
        Reached::Forced => {}
    }
    let copy = env.fixture(fixture).await;
    env.import_roms(&[&copy]).await;
    let romfile = env.single_romfile().await;
    let chd_path = romfile.as_common(&mut env.connection).await.unwrap().path;
    if resized {
        update_romfile(
            &mut env.connection,
            romfile.id,
            &romfile.path,
            u64::try_from(romfile.size).unwrap() + 1,
            romfile.system_id,
        )
        .await
        .unwrap();
    }
    let sha1 = chd_sha1(&chd_path).await;
    env.import_mame_disk_dat(
        "Test System (MAME CHD)",
        &[("disk game", None, &[("disk", &sha1)])],
    )
    .await;
    let mame = find_systems(&mut env.connection)
        .await
        .into_iter()
        .find(|system| system.id != redump.id)
        .unwrap();

    let folder = match reached {
        #[cfg(unix)]
        Reached::SymlinkedFile => {
            let store = env.sibling_directory("store");
            let file_path = store.join("another name.chd");
            std::fs::rename(&chd_path, &file_path).unwrap();
            std::os::unix::fs::symlink(&file_path, &chd_path).unwrap();
            store
        }
        _ => env.system_directory(&redump).await,
    };

    // when the folder its CHD is in is imported again
    let mut args = vec!["import-roms", folder.to_str().unwrap()];
    if matches!(reached, Reached::Forced) {
        args.push("-f");
    }
    env.run(&args).await.unwrap();

    // then the disk does not take the game's file, and is still missing
    let case = format!("{fixture}, {reached:?}, resized: {resized}");
    let contents = std::fs::read(env.fixture_source(fixture)).unwrap();
    assert!(
        std::fs::read(&chd_path).is_ok_and(|kept| kept == contents),
        "the file was moved: {case}"
    );
    let kept_romfile = env.single_romfile().await;
    assert_eq!(kept_romfile.id, romfile.id, "{case}");
    assert_eq!(
        kept_romfile
            .as_common(&mut env.connection)
            .await
            .unwrap()
            .path,
        chd_path,
        "{case}"
    );
    assert!(!env.roms_with_romfiles(&redump).await.is_empty());
    assert!(env.roms_with_romfiles(&mame).await.is_empty(), "{case}");
}
