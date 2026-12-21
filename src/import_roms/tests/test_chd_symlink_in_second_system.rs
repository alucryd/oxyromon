use super::*;
use crate::test_support::TestEnv;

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
        // given a game's CHD, imported, and a second system listing the same
        // game, a symlink to the CHD at the game's place there
        let mut env = TestEnv::with_dat(dat).await;
        let first = env.system().await;
        let copy = env.fixture(fixture).await;
        env.import_roms(&[&copy]).await;
        let romfile = env.single_romfile().await;
        let chd_path = env.romfile_path(&romfile);
        env.import_dat_replacing(
            dat,
            &[
                ("<name>Test System", "<name>Second Test System"),
                (
                    "<description>Test System",
                    "<description>Second Test System",
                ),
            ],
        )
        .await;
        let second = find_systems(&mut env.connection)
            .await
            .into_iter()
            .find(|system| system.id != first.id)
            .unwrap();
        let second_directory = env.system_directory(&second).await;
        let link_path = second_directory.join(chd_path.file_name().unwrap());
        std::fs::create_dir_all(&second_directory).unwrap();
        std::os::unix::fs::symlink(&chd_path, &link_path).unwrap();

        // when the second system's folder is imported
        env.import_roms(&[&second_directory]).await;

        // then the symlink is the second system's game, and the file still the first's
        assert!(
            !chd_path.is_symlink()
                && std::fs::read(&chd_path).ok() == std::fs::read(env.fixture_source(fixture)).ok(),
            "the file was moved: {fixture}"
        );
        assert_eq!(
            std::fs::read_link(&link_path).unwrap(),
            chd_path,
            "{fixture}"
        );
        assert!(
            !env.roms_with_romfiles(&first).await.is_empty(),
            "{fixture}"
        );
        let romfiles = env.romfiles_of(&second).await;
        assert_eq!(romfiles.len(), 1, "{fixture}");
        assert_eq!(env.romfile_path(&romfiles[0]), link_path, "{fixture}");
        assert!(
            env.roms_with_romfiles(&second)
                .await
                .iter()
                .any(|rom| rom.romfile_id == Some(romfiles[0].id)),
            "{fixture}"
        );
    }
}
