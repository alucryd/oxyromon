use super::*;

const A: &[u8] = b"rom a";
const B: &[u8] = b"rom b";
const OTHER: &[u8] = b"other";

/// Converts `games`, which share an archive of `a.iso` and `b.iso` outside arcade,
/// with each of `runs`, beside another `b.iso`, of the game `Other` or of none, then
/// sorts them, which stops when `games` have a name in common: no file is lost, and
/// the last game does not go to the other's place.
async fn assert_other_file_kept(games: [GameRoms<'_>; 2], runs: &[&[&str]], has_common_name: bool) {
    for is_known in [true, false] {
        // given
        let other: GameRoms = ("Other", &[("b.iso", OTHER)]);
        let all_games = [games[0], games[1], other];
        let count = if is_known { 3 } else { 2 };
        let entries: [(&str, &[u8]); 2] = [("a.iso", A), ("b.iso", B)];
        let (mut env, directory) = one_archive(&all_games[..count], &entries).await;
        let other_path = directory.join("b.iso");
        std::fs::write(&other_path, OTHER).unwrap();
        if is_known {
            let system = env.system().await;
            let (_, _, _, sha1) = rom_hashes(OTHER);
            let roms = find_roms(&mut env.connection).await;
            let rom = roms
                .iter()
                .find(|rom| rom.sha1.as_ref() == Some(&sha1))
                .unwrap();
            create_or_update_romfile(
                &mut env.connection,
                &env.progress_bar,
                &other_path,
                &[rom],
                Some(system.id),
            )
            .await
            .unwrap();
        }
        let kept: Vec<(&str, &str, &[u8])> = all_games[..count]
            .iter()
            .flat_map(|(game, roms)| roms.iter().map(move |(name, data)| (*game, *name, *data)))
            .collect();

        // when
        for run in runs {
            let args = [&["convert-roms", "-f", "ORIGINAL", "-a"], *run].concat();
            env.run(&args).await.unwrap();
        }

        // then
        assert!(!directory.join("Games.zip").exists());
        assert_eq!(std::fs::read(&other_path).unwrap(), OTHER);
        assert_roms_kept(&mut env, &kept).await;
        for (game, roms) in games {
            for (name, _) in roms {
                assert!(directory.join(game).join(name).is_file(), "{game}: {name}");
            }
        }

        // when
        let sorted = env.run(&["sort-roms", "-a", "-y"]).await;

        // then
        assert_eq!(sorted.is_err(), has_common_name);
        assert_eq!(std::fs::read(&other_path).unwrap(), OTHER);
        assert_roms_kept(&mut env, &kept).await;
    }
}

#[tokio::test]
async fn test_in_one_run() {
    let games: [GameRoms; 2] = [("Game A", &[("a.iso", A)]), ("Game B", &[("b.iso", B)])];
    assert_other_file_kept(games, &[&[]], false).await;
}

#[tokio::test]
async fn test_in_two_runs() {
    let games: [GameRoms; 2] = [("Game A", &[("a.iso", A)]), ("Game B", &[("b.iso", B)])];
    assert_other_file_kept(games, &[&["-g", "Game A"], &["-g", "Game B"]], false).await;
}

/// The last game lists every file of the archive: nothing in it tells that another
/// game was extracted before.
#[tokio::test]
async fn test_last_game_lists_every_file() {
    let games: [GameRoms; 2] = [
        ("Game A", &[("a.iso", A)]),
        ("Game B", &[("a.iso", A), ("b.iso", B)]),
    ];
    assert_other_file_kept(games, &[&[]], true).await;
}
