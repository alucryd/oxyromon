use super::*;
use crate::test_support::{RecordingTerm, TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    for (fixture, by_system) in [
        "Test Game (USA, Europe) (ISO).chd",
        "Test Game (USA, Europe) (Multiple Tracks).chd",
        "Test Game (USA, Europe) (RDSK).chd",
    ]
    .into_iter()
    .flat_map(|fixture| [(fixture, false), (fixture, true)])
    {
        // given three games of a MAME system listing one disk, the first's CHD
        // at its place, imported, and a symlink to it at the third's
        let mut env = TestEnv::new().await;
        let system_name = "Test System (MAME CHD)";
        let source = env.fixture_source(fixture);
        let sha1 = chd_sha1(&source).await;
        let disks = [("disk", sha1.as_str())];
        env.import_mame_disk_dat(
            system_name,
            &[
                ("gamea", None, &disks),
                ("gameb", None, &disks),
                ("gamec", None, &disks),
            ],
        )
        .await;
        let system = env.system().await;
        let system_directory = env.system_directory(&system).await;
        let chd_path = system_directory.join("gamea").join("disk.chd");
        let link_path = system_directory.join("gamec").join("disk.chd");
        let link_target = PathBuf::from("../gamea/disk.chd");
        let mut import = vec!["import-roms", "-u", "first"];
        if by_system {
            import.extend(["-s", system_name]);
        }
        import.push(system_directory.to_str().unwrap());
        std::fs::create_dir_all(chd_path.parent().unwrap()).unwrap();
        std::fs::copy(&source, &chd_path).unwrap();
        env.run(&import).await.unwrap();
        let romfile = env.single_romfile().await;
        assert_eq!(env.romfile_path(&romfile), chd_path, "{fixture}");
        std::fs::create_dir_all(link_path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&link_target, &link_path).unwrap();

        // when the folder is imported again, the first disk without a file the
        // second game's
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        env.run(&import).await.unwrap();

        // then the symlink is the third game's disk, where it is, and the
        // output names that disk, and its system unless `-s` gave it
        let message = match by_system {
            true => "Already at the place of \"disk\" (gamec), registered there".to_owned(),
            false => format!(
                "Already at the place of \"disk\" (gamec) [{system_name}], registered there"
            ),
        };
        assert!(
            term.contents().contains(&message),
            "missing message in output: {fixture}\n{}",
            term.contents()
        );
        assert!(
            !chd_path.is_symlink() && std::fs::read(&chd_path).ok() == std::fs::read(&source).ok(),
            "the file was moved: {fixture}"
        );
        assert_eq!(
            std::fs::read_link(&link_path).ok().as_ref(),
            Some(&link_target),
            "{fixture}"
        );
        assert!(!system_directory.join("gameb").exists(), "{fixture}");
        let mut paths: Vec<PathBuf> = env
            .romfiles()
            .await
            .iter()
            .map(|romfile| env.romfile_path(romfile))
            .collect();
        paths.sort();
        assert_eq!(paths, [chd_path, link_path], "{fixture}");
        let mut games = Vec::new();
        for rom in env.roms_with_romfiles(&system).await {
            games.push(find_game_by_id(&mut env.connection, rom.game_id).await.name);
        }
        games.sort();
        assert_eq!(games, ["gamea", "gamec"], "{fixture}");
    }
}
