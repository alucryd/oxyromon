use super::*;
use crate::test_support::write_zip;

const S: &[u8] = b"The ROM all games list";
const X: &[u8] = b"The first game's ROM";
const Y: &[u8] = b"The second game's ROM";
const Z: &[u8] = b"The third game's ROM";

/// Writes a ZIP of `roms` at `name`, and imports it.
async fn import_zip(env: &mut TestEnv, name: &str, roms: &[NamedFile<'_>]) -> Vec<u8> {
    let path = env.tmp_directory.join(name);
    write_zip(&path, roms, zip::CompressionMethod::Stored);
    let data = std::fs::read(&path).unwrap();
    env.import_roms(&[&path]).await;
    data
}

/// Updates a library of the games "A" and "B", each in an archive, to a DAT of these
/// `games`, in both orders, and asserts that each archive went whole, as it was but for the
/// names it gives its files, to the game at its index, and that nothing else is left.
async fn assert_whole(games: &[GameRoms<'_>]) {
    for is_reversed in [false, true] {
        // given
        let mut env = TestEnv::new().await;
        let old: [GameRoms<'_>; 2] = [
            ("A", &[("s.rom", S), ("x.rom", X)]),
            ("B", &[("s.rom", S), ("y.rom", Y)]),
        ];
        for (index, (name, roms)) in old.iter().enumerate() {
            env.import_games_dat("Test System", &format!("2025010{index}"), &old[..=index])
                .await;
            import_zip(&mut env, &format!("{name}.zip"), roms).await;
        }

        // when
        update_games(&mut env, games, is_reversed).await;

        // then
        let mut complete = complete_games(&mut env).await;
        complete.sort();
        let mut names: Vec<&str> = games[..2].iter().map(|(name, _)| *name).collect();
        names.sort();
        assert_eq!(complete, names);
        let system = env.system().await;
        let directory = env.system_directory(&system).await;
        let archives = [0, 1].map(|index| format!("{}.zip", games[index].0));
        let files = archives
            .each_ref()
            .map(|name| std::fs::read(directory.join(name)).unwrap());
        for (file, (_, roms)) in files.iter().zip(games) {
            // stored, not compressed
            for (_, data) in *roms {
                assert!(file.windows(data.len()).any(|window| window == *data));
            }
        }
        assert_files(
            &mut env,
            &[(&archives[0], &files[0]), (&archives[1], &files[1])],
            &[],
        )
        .await;
    }
}

#[tokio::test]
async fn two_renamed_archives() {
    assert_whole(&[
        ("C", &[("s.rom", S), ("x.rom", X)]),
        ("D", &[("s.rom", S), ("y.rom", Y)]),
    ])
    .await;
}

/// Each archive's own name is the other game's by now.
#[tokio::test]
async fn two_traded_archives() {
    assert_whole(&[
        ("B", &[("s.rom", S), ("x.rom", X)]),
        ("A", &[("s.rom", S), ("y.rom", Y)]),
    ])
    .await;
}

#[tokio::test]
async fn beside_a_game_without_files() {
    assert_whole(&[
        ("C", &[("s.rom", S), ("x.rom", X)]),
        ("D", &[("s.rom", S), ("y.rom", Y)]),
        ("A 2", &[("s.rom", S), ("z.rom", Z)]),
    ])
    .await;
}

/// A dropped game's loose copy leaves the archive its place, the only one there is.
#[tokio::test]
async fn beside_a_spare_copy() {
    for is_reversed in [false, true] {
        // given
        let mut env = library_beside(&[("A", &[("a.rom", S), ("z.rom", Z)])], &[]).await;
        let games: [GameRoms<'_>; 2] = [
            ("A", &[("a.rom", S), ("z.rom", Z)]),
            ("B", &[("s.rom", S), ("x.rom", X)]),
        ];
        env.import_games_dat("Test System", "20250301", &games)
            .await;
        let archive = import_zip(&mut env, "B.zip", games[1].1).await;

        // when
        let games: [GameRoms<'_>; 2] =
            [("C", &[("s.rom", S), ("x.rom", X)]), ("D", &[("y.rom", Y)])];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_eq!(complete_games(&mut env).await, ["C"]);
        assert_files(
            &mut env,
            &[("C.zip", &archive), ("Trash/a.rom", S), ("Trash/z.rom", Z)],
            &[],
        )
        .await;
    }
}

/// Two archives of the same bytes, one place, which is that of the second one.
#[tokio::test]
async fn at_the_place_of_a_copy() {
    // given
    let mut env = TestEnv::new().await;
    let roms: [NamedFile<'_>; 2] = [("s.rom", S), ("x.rom", X)];
    let games: [GameRoms<'_>; 2] = [("A", &roms), ("B", &roms)];
    for (index, (name, roms)) in games.iter().enumerate() {
        env.import_games_dat("Test System", &format!("2025010{index}"), &games[..=index])
            .await;
        import_zip(&mut env, &format!("{name}.zip"), roms).await;
    }

    // when
    let roms: [NamedFile<'_>; 2] = [("s 2.rom", S), ("x 2.rom", X)];
    update_games(&mut env, &[("B", &roms)], false).await;

    // then
    assert_eq!(complete_games(&mut env).await, ["B"]);
    let system = env.system().await;
    let path = env.system_directory(&system).await.join("B.zip");
    let archive = std::fs::read(path).unwrap();
    assert_files(&mut env, &[("B.zip", &archive)], &[]).await;
}

/// No game is a dropped one's: the file goes to one that lists it, and the archive, which
/// holds the other one too, to the trash.
#[tokio::test]
async fn of_a_dropped_game() {
    for is_reversed in [false, true] {
        // given
        let mut env = TestEnv::new().await;
        let roms: [NamedFile<'_>; 2] = [("s.rom", S), ("x.rom", X)];
        env.import_games_dat("Test System", "20250101", &[("A", &roms)])
            .await;
        let archive = import_zip(&mut env, "A.zip", &roms).await;

        // when
        let games: [GameRoms<'_>; 2] = [
            ("A 2", &[("y 1.rom", S), ("y 2.rom", Y)]),
            ("B", &[("z 1.rom", S), ("z 2.rom", Z)]),
        ];
        update_games(&mut env, &games, is_reversed).await;

        // then
        assert_files(&mut env, &[("Trash/A.zip", &archive), ("y 1.rom", S)], &[]).await;
    }
}
