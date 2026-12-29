use super::*;

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";

/// Imports the ROMs of `games` from a folder per game.
async fn import(env: &mut TestEnv, games: &[GameRoms<'_>]) {
    for (index, (_, files)) in games.iter().enumerate() {
        let folder = env.tmp_directory.join(index.to_string());
        std::fs::create_dir(&folder).unwrap();
        for (name, data) in *files {
            std::fs::write(folder.join(name), data).unwrap();
        }
        let folder = folder.to_str().unwrap();
        env.run(&["import-roms", "-u", "first", folder])
            .await
            .unwrap();
    }
}

/// Both would take the archive's name, so one would replace the other: they stay with
/// the archive, and the other games are sorted.
#[tokio::test]
async fn test_two_for_one_place() {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        (ALPHA, &[("a.rom", b"alpha one"), ("b.rom", b"alpha two")]),
        (BETA, &[("c.rom", b"beta")]),
    ];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    import(&mut env, &games).await;
    import_patch(&mut env, ALPHA, "a.rom", b'1').await;
    import_patch(&mut env, ALPHA, "b.rom", b'2').await;
    env.run(&["convert-roms", "-a", "-f", "ZIP"]).await.unwrap();
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let mut expected = files(&directory);
    for name in ["Alpha (USA).zip", "a.ips", "b.ips"] {
        assert!(expected.contains_key(name), "{name}: {:?}", expected.keys());
    }
    let beta = expected.remove("Beta (Europe).zip").unwrap();
    expected.insert("1G1R/Beta (Europe).zip".to_owned(), beta);

    for _ in 0..2 {
        // when
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        env.run(&["sort-roms", "-a", "-y", "-o", "US", "EU"])
            .await
            .unwrap();

        // then
        assert_eq!(files(&directory), expected);
        for romfile in env.romfiles().await {
            assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
        }
        let output = term.contents();
        assert!(
            output
                .contains("leaving \"Test System/Alpha (USA).zip\" and its patches where they are"),
            "{output}"
        );
    }
}
