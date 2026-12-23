use crate::test_support::{TestEnv, chd_sha1};

const FIXTURE: &str = "Test Game (USA, Europe) (ISO).chd";

#[tokio::test]
async fn test() {
    for flag in ["-d", "-t"] {
        for library_first in [false, true] {
            // given a disk's place that holds a symlink to its CHD, kept outside
            // the library
            let mut env = TestEnv::new().await;
            let source = env.fixture_source(FIXTURE);
            let sha1 = chd_sha1(&source).await;
            env.import_mame_disk_dat(
                "Test System (MAME DVD CHD)",
                &[("dvdgame", None, &[("dvddisk", &sha1)])],
            )
            .await;
            let system = env.system().await;
            let system_directory = env.system_directory(&system).await;
            let link_path = system_directory.join("dvdgame").join("dvddisk.chd");
            let store = env.tmp_directory.join("store");
            let chd_path = store.join("dvddisk.chd");
            std::fs::create_dir_all(link_path.parent().unwrap()).unwrap();
            std::fs::create_dir(&store).unwrap();
            std::fs::copy(&source, &chd_path).unwrap();
            std::os::unix::fs::symlink(&chd_path, &link_path).unwrap();

            // when both folders are imported, the CHD's again once the disk is,
            // trashing or deleting duplicates
            let mut folders = vec![&system_directory, &store];
            if !library_first {
                folders.insert(0, &store);
            }
            for folder in folders {
                env.run(&["import-roms", flag, folder.to_str().unwrap()])
                    .await
                    .unwrap();
            }

            // then the CHD is no duplicate of the disk that leads to it
            let layout = format!("{flag}, library first: {library_first}");
            let contents = std::fs::read(&source).unwrap();
            assert!(
                std::fs::read(&chd_path).is_ok_and(|kept| kept == contents),
                "the file is gone: {layout}"
            );
            assert_eq!(std::fs::read_link(&link_path).unwrap(), chd_path);
            let romfile = env.single_romfile().await;
            assert_eq!(env.romfile_path(&romfile), link_path, "{layout}");
            let roms = env.roms_with_romfiles(&system).await;
            assert_eq!(roms.len(), 1, "{layout}");
            assert_eq!(roms[0].romfile_id, Some(romfile.id), "{layout}");
        }
    }
}
