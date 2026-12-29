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

/// Sorts copies the settings no longer want where they are, checks that one run is
/// enough, and that no game to keep loses a file to the purge that follows.
async fn check(
    (game_subfolders, options, places): (&str, &[&str], [&str; 2]),
    new_options: &[&str],
    expected: [&str; 2],
    kept: &[&str],
) {
    // given
    let mut env = library_with_copies(game_subfolders, options, places).await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "never", system.id).await;

    // when
    let output = sort(&mut env, new_options).await.unwrap();

    // then
    assert!(!output.contains("is already taken"), "{output}");
    assert_eq!(copies(&mut env).await, expected);
    let rows = env.rows().await;
    sort(&mut env, new_options).await.unwrap();
    assert_eq!(env.rows().await, rows);

    env.run(&["purge-roms", "-t", "-o", "-y"]).await.unwrap();
    for (game_name, path) in [EUROPE, USA].iter().zip(expected) {
        if kept.contains(game_name) {
            let roms = rom_paths(&mut env, game_name).await;
            assert_eq!(roms.len(), 2, "{roms:?}");
            assert_eq!(roms[0].1, path);
        }
    }
}

/// Each copy is in the other's place: the games exchange them.
#[tokio::test]
async fn test_other_1g1r_region() {
    let copies = ["Trash/1.bin", "1G1R/1.bin"];
    let expected = ["1G1R/1.bin", "Trash/1.bin"];
    let given: (&str, &[&str], _) = ("never", &["-o", "US"], copies);
    check(given, &["-o", "EU"], expected, &[EUROPE]).await;
}

/// The other copy already has the place of both.
#[tokio::test]
async fn test_added_region() {
    let given: (&str, &[&str], _) = ("never", &["-r", "US"], ["Trash/1.bin", "1.bin"]);
    check(given, &["-r", "US", "EU"], ["1.bin"; 2], &[EUROPE, USA]).await;
}

/// Neither copy is in the place where both go now.
#[tokio::test]
async fn test_one_place_again() {
    let undone: (&str, &[&str], _) = ("never", &["-o", "US"], ["Trash/1.bin", "1G1R/1.bin"]);
    let set_back: (&str, &[&str], _) = ("always", &[], ["Game (Europe)/1.bin", "Game (USA)/1.bin"]);
    for given in [undone, set_back] {
        check(given, &[], ["1.bin"; 2], &[EUROPE, USA]).await;
    }
}
