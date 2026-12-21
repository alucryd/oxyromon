use super::*;
use crate::test_support::{TestEnv, chd_sha1};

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
        // given a Redump game's CHD, imported, and a MAME disk of a system
        // kept in another folder imported as a symlink to it
        let mut env = TestEnv::with_dat(dat).await;
        let redump = env.system().await;
        let copy = env.fixture(fixture).await;
        env.import_roms(&[&copy]).await;
        let romfile = env.single_romfile().await;
        let chd_path = env.romfile_path(&romfile);
        let sha1 = chd_sha1(&chd_path).await;
        env.import_mame_disk_dat(
            "Test Arcade (MAME CHD)",
            &[("disk game", None, &[("disk", &sha1)])],
        )
        .await;
        let mame = find_systems(&mut env.connection)
            .await
            .into_iter()
            .find(|system| system.id != redump.id)
            .unwrap();
        let mame_directory = env.system_directory(&mame).await;
        let link_path = mame_directory.join("disk game").join("disk.chd");
        std::fs::create_dir_all(link_path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&chd_path, &link_path).unwrap();
        env.import_roms(&[&mame_directory]).await;
        assert_eq!(env.roms_with_romfiles(&mame).await.len(), 1, "{fixture}");

        // when an update renames the Redump game
        env.import_dat_replacing(
            dat,
            &[
                ("<version>20", "<version>21"),
                ("Test Game", "Renamed Game"),
            ],
        )
        .await;

        // then its CHD follows it, whatever the disk's row leads to
        let renamed_name = romfile.path.replace("Test Game", "Renamed Game");
        let renamed_path = env.rom_directory.join(&renamed_name);
        assert_ne!(renamed_path, chd_path);
        assert!(
            !renamed_path.is_symlink()
                && std::fs::read(&renamed_path).ok()
                    == std::fs::read(env.fixture_source(fixture)).ok(),
            "the file is not at the renamed game's place: {fixture}"
        );
        let redump_directory = env.system_directory(&redump).await;
        assert!(!redump_directory.join("Trash").exists(), "{fixture}");
        let romfiles = env.romfiles_of(&redump).await;
        assert_eq!(romfiles.len(), 1, "{fixture}");
        assert_eq!(romfiles[0].path, renamed_name, "{fixture}");
        assert!(
            env.roms_with_romfiles(&redump)
                .await
                .iter()
                .any(|rom| rom.romfile_id == Some(romfiles[0].id)),
            "{fixture}"
        );
    }
}
