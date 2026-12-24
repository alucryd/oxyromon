use super::*;

const EUROPE: &str = "Game (Europe)";
const USA: &str = "Game (USA)";

/// The library of two releases that share `1.bin`, sorted with these options: each
/// has its own copy then, at `expected` for Europe's and the USA's.
async fn library_with_copies(
    game_subfolders: &str,
    options: &[&str],
    expected: [&str; 2],
) -> TestEnv {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        (EUROPE, &[("1.bin", b"same"), ("a.cue", b"a")]),
        (USA, &[("1.bin", b"same"), ("b.cue", b"b")]),
    ];
    flat_library(&mut env, &games).await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", game_subfolders, system.id)
        .await;
    sort(&mut env, options).await.unwrap();
    assert_eq!(copies(&mut env).await, expected);
    env
}

/// Sorts with these options, and returns what it printed.
async fn sort(env: &mut TestEnv, options: &[&str]) -> Result<String> {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&[&["sort-roms", "-a", "-y"], options].concat())
        .await?;
    Ok(term.contents())
}

/// Where the `1.bin` of each game is, having checked that its file is there.
async fn copies(env: &mut TestEnv) -> [String; 2] {
    for romfile in env.romfiles().await {
        assert!(env.romfile_path(&romfile).is_file(), "{}", romfile.path);
    }
    let mut paths = vec![];
    for name in [EUROPE, USA] {
        let (rom_name, path) = rom_paths(env, name).await.remove(0);
        assert_eq!(rom_name, "1.bin");
        paths.push(path);
    }
    paths.try_into().unwrap()
}

/// Each copy is in the other's place, so both stay: the elected game's in the trash.
#[tokio::test]
async fn test_other_1g1r_region() {
    // given
    let places = ["Trash/1.bin", "1G1R/1.bin"];
    let mut env = library_with_copies("never", &["-o", "US"], places).await;

    for _ in 0..2 {
        // when
        let output = sort(&mut env, &["-o", "EU"]).await.unwrap();

        // then
        assert_eq!(output.matches("is already taken").count(), 2, "{output}");
        assert_eq!(copies(&mut env).await, places);
        assert_eq!(rom_paths(&mut env, EUROPE).await[1].1, "1G1R/a.cue");
        assert_eq!(rom_paths(&mut env, USA).await[1].1, "Trash/b.cue");
    }
}

/// The copy in the trash stays there, as the other one has the place of both.
#[tokio::test]
async fn test_added_region() {
    // given
    let places = ["Trash/1.bin", "1.bin"];
    let mut env = library_with_copies("never", &["-r", "US"], places).await;

    for _ in 0..2 {
        // when
        let output = sort(&mut env, &["-r", "US", "EU"]).await.unwrap();

        // then
        assert_eq!(output.matches("is already taken").count(), 1, "{output}");
        assert_eq!(copies(&mut env).await, places);
        assert_eq!(rom_paths(&mut env, EUROPE).await[1].1, "a.cue");
    }
}

/// Neither copy is in the place where both go now: the run stops before it moves
/// anything, until the earlier settings are back.
#[tokio::test]
async fn test_one_place_again() {
    let cases: [(&str, &[&str], [&str; 2]); 2] = [
        ("never", &["-o", "US"], ["Trash/1.bin", "1G1R/1.bin"]),
        ("always", &[], ["Game (Europe)/1.bin", "Game (USA)/1.bin"]),
    ];
    for (game_subfolders, options, places) in cases {
        // given
        let mut env = library_with_copies(game_subfolders, options, places).await;
        let system = env.system().await;
        let rows = env.rows().await;
        env.set_string("GAME_SUBFOLDERS", "never", system.id).await;

        for _ in 0..2 {
            // when
            let error = sort(&mut env, &[]).await.unwrap_err().to_string();

            // then
            assert!(error.contains("would both be moved to"), "{error}");
            assert_eq!(copies(&mut env).await, places);
            assert_eq!(env.rows().await, rows);
        }

        // and when, then
        env.set_string("GAME_SUBFOLDERS", game_subfolders, system.id)
            .await;
        sort(&mut env, options).await.unwrap();
        assert_eq!(env.rows().await, rows);
    }
}
