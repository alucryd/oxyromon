use super::*;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    for fixture in [
        "Test Game (USA, Europe) (ISO).chd",
        "Test Game (USA, Europe) (Multiple Tracks).chd",
        "Test Game (USA, Europe) (RDSK).chd",
    ] {
        // given a disk's place that holds a symlink to its CHD, kept outside the
        // library under another name, imported
        let mut env = TestEnv::new().await;
        let source = env.fixture_source(fixture);
        let sha1 = chd_sha1(&source).await;
        env.import_mame_disk_dat(
            "Test System (MAME CHD)",
            &[("disk game", None, &[("disk", &sha1)])],
        )
        .await;
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        let link_path = system_directory.join("disk game").join("disk.chd");
        let store = env.sibling_directory("store");
        let chd_path = store.join("another name.chd");
        std::fs::create_dir_all(link_path.parent().unwrap()).unwrap();
        std::fs::copy(&source, &chd_path).unwrap();
        std::os::unix::fs::symlink(&chd_path, &link_path).unwrap();
        env.import_roms(&[&system_directory]).await;
        let romfile = env.single_romfile().await;
        assert_eq!(env.romfile_path(&romfile), link_path);

        // and whose size is no longer the one its row has, as when it is
        // recompressed outside oxyROMon
        update_romfile(
            &mut env.connection,
            romfile.id,
            &romfile.path,
            u64::try_from(romfile.size).unwrap() + 1,
            romfile.system_id,
        )
        .await
        .unwrap();

        // when the CHD's folder is imported, deleting duplicates
        env.run(&["import-roms", "-d", store.to_str().unwrap()])
            .await
            .unwrap();

        // then the CHD is no duplicate of the disk that leads to it
        let contents = std::fs::read(&source).unwrap();
        assert!(
            std::fs::read(&chd_path).is_ok_and(|kept| kept == contents),
            "the file is gone: {fixture}"
        );
        assert_eq!(std::fs::read_link(&link_path).unwrap(), chd_path);
        assert_eq!(env.single_romfile().await.id, romfile.id);
        let roms = env.roms_with_romfiles(&system).await;
        assert_eq!(roms.len(), 1);
        assert_eq!(roms[0].romfile_id, Some(romfile.id));
    }
}
