use super::*;

const A: &[u8] = b"rom a";
const B: &[u8] = b"rom b";
const C: &[u8] = b"rom c";
const OTHER: &[u8] = b"other";
const TO_ORIGINAL: [&str; 4] = ["convert-roms", "-f", "ORIGINAL", "-a"];

/// Runs `convert-roms` with `args` and checks that the file at `path`, which holds
/// `data`, was left as it was, with a warning.
async fn assert_left(env: &mut TestEnv, args: &[&str], path: &Path, data: &[u8]) {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(args).await.unwrap();
    let output = term.contents();
    let name = path.file_name().unwrap().to_str().unwrap();
    let message = format!("{name}\" already exists, skipping");
    assert!(output.contains(&message), "{output}");
    assert_eq!(std::fs::read(path).unwrap(), data);
}

/// An unknown file in the folder of a game that shares its archive.
#[tokio::test]
async fn test_in_game_folder() {
    for check in [&[][..], &["--no-check"]] {
        // given
        let games: [GameRoms; 2] = [
            ("Game A", &[("a.iso", A), ("b.iso", B)]),
            ("Game B", &[("c.iso", C)]),
        ];
        let entries: [(&str, &[u8]); 3] = [("a.iso", A), ("b.iso", B), ("c.iso", C)];
        let kept = [
            ("Game A", "a.iso", A),
            ("Game A", "b.iso", B),
            ("Game B", "c.iso", C),
        ];
        let (mut env, directory) = one_archive(&games, &entries).await;
        let folder = directory.join("Game A");
        let path = folder.join("b.iso");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(&path, OTHER).unwrap();
        let args = [&TO_ORIGINAL[..], check].concat();

        // when
        assert_left(&mut env, &args, &path, OTHER).await;

        // then
        assert!(!folder.join("a.iso").exists());
        assert!(directory.join("Games.zip").is_file());
        assert!(directory.join("Game B").join("c.iso").is_file());
        assert_roms_kept(&mut env, &kept).await;

        // when
        std::fs::remove_file(&path).unwrap();
        env.run(&args).await.unwrap();

        // then
        assert!(!directory.join("Games.zip").exists());
        assert_eq!(std::fs::read(&path).unwrap(), B);
        assert_roms_kept(&mut env, &kept).await;
    }
}

/// The last game of a shared archive, in a run of its own, lists every file of it:
/// it goes beside the archive, as the game of any archive of one game.
#[tokio::test]
async fn test_last_game_lists_every_file() {
    // given
    let games: [GameRoms; 2] = [
        ("Game A", &[("a.iso", A)]),
        ("Game B", &[("a.iso", A), ("b.iso", B)]),
    ];
    let kept = [
        ("Game A", "a.iso", A),
        ("Game B", "a.iso", A),
        ("Game B", "b.iso", B),
    ];
    let (mut env, directory) = one_archive(&games, &[("a.iso", A), ("b.iso", B)]).await;
    let path = directory.join("b.iso");
    std::fs::write(&path, OTHER).unwrap();
    env.run(&[&TO_ORIGINAL[..], &["-g", "Game A"]].concat())
        .await
        .unwrap();

    // when
    assert_left(&mut env, &TO_ORIGINAL, &path, OTHER).await;

    // then
    assert!(!directory.join("a.iso").exists());
    assert!(directory.join("Games.zip").is_file());
    assert_roms_kept(&mut env, &kept).await;

    // when
    std::fs::remove_file(&path).unwrap();
    env.run(&TO_ORIGINAL).await.unwrap();

    // then
    assert!(!directory.join("Games.zip").exists());
    assert_eq!(std::fs::read(&path).unwrap(), B);
    assert_roms_kept(&mut env, &kept).await;
}

/// Two games with an archive each and a file of the same name.
#[tokio::test]
async fn test_other_game() {
    // given
    let games: [GameRoms; 3] = [
        ("Game A", &[("a.iso", A), ("x.iso", A)]),
        ("Game B", &[("b.iso", B), ("x.iso", B)]),
        ("Game C", &[("c.iso", C), ("d.iso", C)]),
    ];
    let mut env = TestEnv::new().await;
    env.import_games_dat("Test System", "1", &games).await;
    for (game, roms) in games {
        let path = env.tmp_directory.join(format!("{game}.zip"));
        write_zip(&path, roms, zip::CompressionMethod::Stored);
        env.import_roms(&[&path]).await;
    }
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    assert!(directory.join("Game B.zip").is_file());
    let kept: Vec<(&str, &str, &[u8])> = games
        .iter()
        .flat_map(|(game, roms)| roms.iter().map(move |(name, data)| (*game, *name, *data)))
        .collect();
    let path = directory.join("x.iso");

    // when
    assert_left(&mut env, &TO_ORIGINAL, &path, A).await;

    // then
    assert!(!directory.join("b.iso").exists());
    assert!(directory.join("Game B.zip").is_file());
    assert!(directory.join("c.iso").is_file());
    assert_roms_kept(&mut env, &kept).await;

    // when
    env.run(&["convert-roms", "-f", "ZIP", "-a", "-g", "Game A"])
        .await
        .unwrap();
    env.run(&[&TO_ORIGINAL[..], &["-g", "Game B"]].concat())
        .await
        .unwrap();

    // then
    assert!(!directory.join("Game B.zip").exists());
    assert_eq!(std::fs::read(&path).unwrap(), B);
    assert_roms_kept(&mut env, &kept).await;
}
