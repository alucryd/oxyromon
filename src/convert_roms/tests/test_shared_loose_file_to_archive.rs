use super::*;

const SHARED: (&str, &[u8]) = ("shared.rom", b"what the games share");
const ALPHA: GameRoms<'_> = ("Alpha", &[("alpha.rom", b"alpha's own"), SHARED]);
const BETA: GameRoms<'_> = ("Beta", &[("beta.rom", b"beta's own"), SHARED]);
const GAMMA: GameRoms<'_> = ("Gamma", &[SHARED]);
const DELTA: GameRoms<'_> = ("Delta", &[SHARED]);
const FORMATS: [(&str, &str); 2] = [("ZIP", "zip"), ("7Z", "7z")];

/// The archives of `games`, by name, in `directory`.
fn archives(directory: &Path, games: &[GameRoms<'_>], extension: &str) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = games
        .iter()
        .map(|(game, _)| directory.join(format!("{game}.{extension}")))
        .collect();
    paths.sort();
    paths
}

/// Imports the files of `game`, in a folder.
async fn import_game(env: &mut TestEnv, (game, roms): GameRoms<'_>) {
    let folder = env.tmp_directory.join(game);
    std::fs::create_dir(&folder).unwrap();
    for (name, data) in roms {
        std::fs::write(folder.join(name), data).unwrap();
    }
    env.run(&["import-roms", "-u", "first", folder.to_str().unwrap()])
        .await
        .unwrap();
}

/// Checks that each ROM of `games` is in the archive of its game, which `check-roms`
/// passes, and that nothing else is in `directory`.
async fn assert_all_archived(
    env: &mut TestEnv,
    directory: &Path,
    games: &[GameRoms<'_>],
    extension: &str,
) {
    let paths = archives(directory, games, extension);
    assert!(contents(directory).into_keys().eq(paths));
    let system = env.system().await;
    let games = find_games(&mut env.connection).await;
    let romfiles = env.romfiles().await;
    for rom in env.roms_with_romfiles(&system).await {
        let game = games.iter().find(|game| game.id == rom.game_id).unwrap();
        let path = directory.join(format!("{}.{extension}", game.name));
        let romfile = romfiles
            .iter()
            .find(|romfile| Some(romfile.id) == rom.romfile_id)
            .unwrap();
        assert_eq!(env.romfile_path(romfile), path);
    }
    assert_all_complete(env).await;
}

#[tokio::test]
async fn test_every_game() {
    for (format, extension) in FORMATS {
        for games in [
            &[ALPHA, BETA][..],
            &[ALPHA, GAMMA],
            &[BETA, DELTA, GAMMA],
            &[DELTA, GAMMA],
        ] {
            // given
            let (mut env, directory) = loose_games(games).await;

            // when
            convert_all(&mut env, &[format]).await;

            // then
            assert_all_archived(&mut env, &directory, games, extension).await;
        }
    }
}

/// The file stays for the games that are not converted, and goes with the last one.
#[tokio::test]
async fn test_one_game_at_a_time() {
    for (format, extension) in FORMATS {
        for games in [[ALPHA, BETA, GAMMA], [GAMMA, DELTA, ALPHA]] {
            // given
            let (mut env, directory) = loose_games(&games).await;
            let shared_path = directory.join(SHARED.0);

            for (index, (game, _)) in games.iter().enumerate() {
                // when
                let output = convert_all(&mut env, &[format, "--game-exact", game]).await;

                // then
                let is_last = index + 1 == games.len();
                assert_eq!(shared_path.is_file(), !is_last);
                assert_eq!(
                    output.contains("still holds ROMs that were not converted, keeping it"),
                    !is_last,
                    "{output}"
                );
                assert_all_complete(&mut env).await;
            }
            assert_all_archived(&mut env, &directory, &games, extension).await;
        }
    }
}

/// It leaves no archive that would be in its way once the file is replaced.
#[tokio::test]
async fn test_game_that_fails_its_check() {
    for (format, extension) in FORMATS {
        // given
        let (mut env, directory) = loose_games(&[ALPHA, BETA]).await;
        env.corrupt(&directory.join("alpha.rom")).await;

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert!(output.contains("Integrity check failed"), "{output}");
        let names = ["alpha.rom", SHARED.0, &format!("Beta.{extension}")];
        assert_eq!(dir_entry_names(&directory), names.map(str::to_owned).into());
        assert_roms_kept(&mut env, &[("Alpha", SHARED.0, SHARED.1)]).await;

        // when
        std::fs::write(directory.join("alpha.rom"), ALPHA.1[0].1).unwrap();
        convert_all(&mut env, &[format]).await;

        // then
        assert_all_archived(&mut env, &directory, &[ALPHA, BETA], extension).await;
    }
}

/// Neither of the two games that share it is converted, and the run goes on with the next.
#[tokio::test]
async fn test_damaged_shared_file() {
    for (format, extension) in FORMATS {
        // given
        let (mut env, directory) =
            loose_games(&[GAMMA, DELTA, ("Omega", &[("omega.rom", b"omega's own")])]).await;
        env.corrupt(&directory.join(SHARED.0)).await;

        // when
        let output = convert_all(&mut env, &[format]).await;

        // then
        assert_eq!(
            output.matches("Integrity check failed").count(),
            2,
            "{output}"
        );
        assert!(directory.join(SHARED.0).is_file());
        for (game, is_converted) in [("Gamma", false), ("Delta", false), ("Omega", true)] {
            let path = directory.join(format!("{game}.{extension}"));
            assert_eq!(path.is_file(), is_converted, "{game}");
        }
    }
}

/// An import converts the game it completes, not the others.
#[tokio::test]
async fn test_import_with_preferred_format() {
    for (format, extension) in FORMATS {
        // given
        let mut env = TestEnv::new().await;
        env.import_games_dat("Test System", "1", &[ALPHA, BETA])
            .await;
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        import_game(&mut env, ALPHA).await;
        env.set_string("PREFER_FORMAT", format, system.id).await;

        // when
        import_game(&mut env, BETA).await;

        // then
        assert!(directory.join(format!("Beta.{extension}")).is_file());
        assert_roms_kept(
            &mut env,
            &[
                ("Alpha", "alpha.rom", ALPHA.1[0].1),
                ("Alpha", SHARED.0, SHARED.1),
            ],
        )
        .await;
        assert_all_complete(&mut env).await;
    }
}

/// Another run converts "Beta" while this one converts "Alpha": its missing file does not
/// stop this run, and the one still there for "Gamma" is not added to its archive again.
#[tokio::test]
async fn test_converted_meanwhile() {
    for beta in [BETA, ("Beta", &BETA.1[..1]), ("Beta", GAMMA.1)] {
        for (format, extension) in FORMATS {
            // given
            let games = [ALPHA, beta, GAMMA];
            let (mut env, directory) = loose_games(&games).await;
            let mut other = other_connection(&mut env).await;
            let (progress_bar, term) = RecordingTerm::progress_bar();
            env.progress_bar = progress_bar;
            term.on_text("Compressing", move || {
                block_on(async move {
                    let args = ["convert-roms", "-a", "-f", format, "--game-exact", "Beta"];
                    let matches = subcommand().get_matches_from(args);
                    main(&mut other, &matches, &ProgressBar::hidden())
                        .await
                        .unwrap();
                });
            });

            // when
            env.run(&["convert-roms", "-a", "-f", format])
                .await
                .unwrap();

            // then
            let output = term.contents();
            assert!(
                output.contains("\"Beta\" converted or moved meanwhile, skipping"),
                "{output}"
            );
            assert_all_archived(&mut env, &directory, &games, extension).await;
        }
    }
}

/// Two CDs in CHDs whose equal CUE sheets are one file.
#[tokio::test]
async fn test_sheet_of_two_chds() {
    const SHEET: &[u8] = b"FILE \"1.bin\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n\
        FILE \"2.bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 01 00:00:00\n";
    for (format, extension) in FORMATS {
        // given
        let tracks = [1, 2].map(|seed| [1, 2].map(|n| synthetic_bytes(20 * 2352, seed, n)));
        let roms = tracks
            .each_ref()
            .map(|[one, two]| [("disc.cue", SHEET), ("1.bin", &**one), ("2.bin", &**two)]);
        let games: [GameRoms; 2] = [("Alpha", &roms[0]), ("Beta", &roms[1])];
        let mut env = TestEnv::new().await;
        env.import_games_dat("Test System", "1", &games).await;
        for game in games {
            import_game(&mut env, game).await;
            convert_all(&mut env, &["CHD"]).await;
            env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        }
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        assert_eq!(
            dir_entry_names(&directory),
            ["Alpha.chd", "Beta.chd", "disc.cue"]
                .map(str::to_owned)
                .into()
        );

        // when
        convert_all(&mut env, &[format, "--game-exact", "Alpha"]).await;

        // then
        assert!(directory.join("disc.cue").is_file());
        assert_all_complete(&mut env).await;

        // when
        convert_all(&mut env, &[format]).await;

        // then
        assert_all_archived(&mut env, &directory, &games, extension).await;
    }
}

/// A disk that two games share, in an ORE of its own as earlier versions wrote each.
#[tokio::test]
async fn test_ore_of_a_disk() {
    const DISKS: [&str; 2] = [
        "Test Game (Europe) (Disk 1).ipf",
        "Test Game (Europe) (Disk 2).ipf",
    ];
    for (format, extension) in FORMATS {
        // given
        let mut env = TestEnv::new().await;
        let disks = DISKS.map(|disk| std::fs::read(env.fixture_source(disk)).unwrap());
        let alpha = [(DISKS[0], &*disks[0]), (DISKS[1], &*disks[1])];
        let games: [GameRoms; 2] = [("Alpha", &alpha), ("Beta", &alpha[1..])];
        env.import_games_dat("Commodore - Amiga", "1", &games[..1])
            .await;
        env.import_disk_ores("amiga", &DISKS).await;
        env.import_games_dat("Commodore - Amiga", "2", &games).await;
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        let shared_path = directory.join(DISKS[1]).with_extension("ore");
        let shared = std::fs::read(&shared_path).unwrap();
        let (progress_bar, system_id) = (env.progress_bar.clone(), Some(system.id));
        let roms = find_roms(&mut env.connection).await;
        let roms: Vec<&Rom> = roms.iter().filter(|rom| rom.name == DISKS[1]).collect();
        assert_eq!(roms.len(), 2);
        create_or_update_romfile(
            &mut env.connection,
            &progress_bar,
            &shared_path,
            &roms,
            system_id,
        )
        .await
        .unwrap();
        compute_system_completion(&mut env.connection, &progress_bar, &system)
            .await
            .unwrap();

        // when
        convert_all(&mut env, &[format, "--game-exact", "Alpha"]).await;

        // then
        assert!(directory.join(format!("Alpha.{extension}")).is_file());
        assert_eq!(std::fs::read(&shared_path).unwrap(), shared);
        assert_all_complete(&mut env).await;
    }
}
