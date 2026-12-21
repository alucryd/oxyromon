use super::*;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    for fixture in [
        "Test Game (USA, Europe) (ISO).chd",
        "Test Game (USA, Europe) (Multiple Tracks).chd",
        "Test Game (USA, Europe) (RDSK).chd",
    ] {
        // given two games of a MAME system listing one disk, the first's CHD at
        // its place and a symlink to it at the second's, both imported
        let mut env = TestEnv::new().await;
        let source = env.fixture_source(fixture);
        let sha1 = chd_sha1(&source).await;
        let disks = [("disk", sha1.as_str())];
        env.import_mame_disk_dat(
            "Test System (MAME CHD)",
            &[("gamea", None, &disks), ("gameb", None, &disks)],
        )
        .await;
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        let chd_path = system_directory.join("gamea").join("disk.chd");
        let link_path = system_directory.join("gameb").join("disk.chd");
        let import = [
            "import-roms",
            "-u",
            "first",
            system_directory.to_str().unwrap(),
        ];
        std::fs::create_dir_all(chd_path.parent().unwrap()).unwrap();
        std::fs::copy(&source, &chd_path).unwrap();
        env.run(&import).await.unwrap();
        std::fs::create_dir_all(link_path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("../gamea/disk.chd", &link_path).unwrap();
        env.run(&import).await.unwrap();
        assert_eq!(env.romfiles().await.len(), 2, "{fixture}");

        // when an update renames the first game
        env.update_mame_disk_dat(
            "Test System (MAME CHD)",
            &[("gamenew", None, &disks), ("gameb", None, &disks)],
        )
        .await;

        // then its CHD follows it, whatever the second game's row leads to
        let renamed_path = system_directory.join("gamenew").join("disk.chd");
        assert!(
            !renamed_path.is_symlink()
                && std::fs::read(&renamed_path).ok() == std::fs::read(&source).ok(),
            "the file is not at the renamed game's place: {fixture}"
        );
        assert!(!system_directory.join("Trash").exists(), "{fixture}");
        let romfile = env
            .romfiles()
            .await
            .into_iter()
            .find(|romfile| env.romfile_path(romfile) == renamed_path)
            .unwrap_or_else(|| panic!("no row leads to the file: {fixture}"));
        let games: Vec<i64> = env
            .roms_with_romfiles(&system)
            .await
            .iter()
            .filter(|rom| rom.romfile_id == Some(romfile.id))
            .map(|rom| rom.game_id)
            .collect();
        assert_eq!(games.len(), 1, "{fixture}");
        assert_eq!(
            find_game_by_id(&mut env.connection, games[0]).await.name,
            "gamenew",
            "{fixture}"
        );
    }
}
