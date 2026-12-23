use super::*;
use crate::test_support::{DAT, NSP_DAT, RVZ_DAT, TestEnv};

const SOURCES: [(&str, &str); 4] = [
    (DAT, "Test Game (USA, Europe).cso"),
    (DAT, "Test Game (USA, Europe) (ISO).chd"),
    (NSP_DAT, "Test Game (USA).nsz"),
    (RVZ_DAT, "Test Game (USA).rvz"),
];

/// A disc or card image in each source format, to ZIP and 7Z: the archive holds
/// it under its ROM's name, beside the source it replaces.
#[tokio::test]
async fn test_archived() {
    for (dat, fixture) in SOURCES {
        for (format, extension) in [("ZIP", "zip"), ("7Z", "7z")] {
            // given
            let mut env = TestEnv::with_dat(dat).await;
            let path = env.fixture(fixture).await;
            env.import_roms(&[&path]).await;
            let romfile = env.single_romfile().await;
            let source = env.romfile_path(&romfile);

            // when
            env.run(&["convert-roms", "-f", format, "-a"])
                .await
                .unwrap();

            // then
            let archive = env.single_romfile().await;
            assert_eq!(archive.id, romfile.id);
            assert_eq!(archive.parent_id, None);
            let archive = env.romfile_path(&archive);
            assert_eq!(archive, source.with_extension(extension));
            assert!(!source.exists(), "{fixture} to {format}");
            let system = env.system().await;
            let roms = env.roms_with_romfiles(&system).await;
            let members = CommonRomfile::from_path(&archive)
                .unwrap()
                .as_archive(&env.progress_bar, None)
                .await
                .unwrap();
            assert_eq!(members.len(), 1);
            assert_eq!(members[0].path, roms[0].name);
        }
    }
}

/// An image that is not the ROM its DAT lists: the archive goes, the source and
/// its row stay.
#[tokio::test]
async fn test_failed_check() {
    for (dat, fixture) in SOURCES {
        for format in ["ZIP", "7Z"] {
            // given
            let mut env = TestEnv::with_dat(dat).await;
            let path = env.fixture(fixture).await;
            env.import_roms(&[&path]).await;
            sqlx::query("UPDATE roms SET crc = '00000000', md5 = NULL, sha1 = NULL")
                .execute(&mut *env.connection)
                .await
                .unwrap();
            let romfile = env.single_romfile().await;
            let source = env.romfile_path(&romfile);
            let content = std::fs::read(&source).unwrap();

            // when
            env.run(&["convert-roms", "-f", format, "-a"])
                .await
                .unwrap();

            // then
            assert_eq!(env.single_romfile().await.path, romfile.path);
            assert_eq!(std::fs::read(&source).unwrap(), content);
            let files = std::fs::read_dir(source.parent().unwrap()).unwrap();
            assert_eq!(files.count(), 1, "{fixture} to {format}");
        }
    }
}
