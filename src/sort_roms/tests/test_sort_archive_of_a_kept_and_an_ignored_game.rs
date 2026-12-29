use super::*;
use crate::rebuild_roms::merged_set::*;

const IGNORED: &str = "Beta (Europe)";

/// A kept game, and where its archive is to go: before or after `Trash` in the list of
/// moves.
struct Kept {
    name: &'static str,
    args: [&'static str; 2],
    place: &'static str,
}

const BEFORE_TRASH: Kept = Kept {
    name: "Alpha (USA)",
    args: ["-o", "US"],
    place: "1G1R/Alpha (USA)",
};
const AFTER_TRASH: Kept = Kept {
    name: "Zeta (USA)",
    args: ["-r", "US"],
    place: "Zeta (USA)",
};

/// An archive at `path` of a kept game and an ignored one, and the system's folder. The
/// kept game's second ROM is in it too, or in another one, `Old/other.zip`, which goes
/// first of the two as it was imported first.
async fn shared_archive(kept: &Kept, path: &str, is_split: bool) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        (kept.name, &[("a.rom", b"a"), ("b.rom", b"b")]),
        (IGNORED, &[("c.rom", b"c")]),
    ];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    let mut roms: Vec<(&str, &[u8])> = vec![("a.rom", b"a"), ("c.rom", b"c")];
    match is_split {
        true => store_archive(&mut env, "Old/other.zip", &[("b.rom", b"b")]).await,
        false => roms.push(("b.rom", b"b")),
    }
    store_archive(&mut env, path, &roms).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    (env, directory)
}

/// Sorts, then empties the trash. Returns what both printed.
async fn sort_and_purge(env: &mut TestEnv, kept: &Kept) -> String {
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    env.run(&[&["sort-roms", "-a", "-y"], &kept.args[..]].concat())
        .await
        .unwrap();
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
    term.contents()
}

/// The system's files, by their path in its folder.
fn files(directory: &Path) -> Vec<String> {
    snapshot(directory)
        .into_iter()
        .filter(|(path, ..)| path.is_file())
        .map(|(path, ..)| {
            let path = path.strip_prefix(directory).unwrap();
            path.to_str().unwrap().to_owned()
        })
        .sorted()
        .collect()
}

/// Sorts twice: the archive is still where it was, and has the kept game's ROMs.
async fn check_stays(env: &mut TestEnv, directory: &Path, kept: &Kept, warning: &str) {
    let archive = std::fs::read(directory.join("both.zip")).unwrap();
    let rows = rom_paths(env, kept.name).await;
    for _ in 0..2 {
        // when
        let output = sort_and_purge(env, kept).await;

        // then
        assert!(output.contains(warning), "{output}");
        let stored = std::fs::read(directory.join("both.zip"));
        assert!(stored.is_ok_and(|stored| stored == archive), "{output}");
        assert_eq!(rom_paths(env, kept.name).await, rows);
    }
}

async fn check_two_patches_for_one_place(kept: &Kept) {
    // given
    let (mut env, directory) = shared_archive(kept, "both.zip", false).await;
    store_patch(&mut env, "a.ips", "a.rom").await;
    store_patch(&mut env, "b.ips", "b.rom").await;

    let warning = "Two files would be moved to";
    check_stays(&mut env, &directory, kept, warning).await;
}

crate::test_support::test_cases! { check_two_patches_for_one_place;
    test_two_patches_for_one_place: BEFORE_TRASH,
    test_two_patches_for_one_place_after_the_trash: AFTER_TRASH,
}

async fn check_place_taken(kept: &Kept) {
    // given a file that the database does not know
    let (mut env, directory) = shared_archive(kept, "both.zip", false).await;
    let place = directory.join(format!("{}.zip", kept.place));
    std::fs::create_dir_all(place.parent().unwrap()).unwrap();
    std::fs::write(&place, b"another file").unwrap();

    check_stays(&mut env, &directory, kept, "is already taken").await;
    assert_eq!(std::fs::read(&place).unwrap(), b"another file");
}

crate::test_support::test_cases! { check_place_taken;
    test_place_taken: BEFORE_TRASH,
    test_place_taken_after_the_trash: AFTER_TRASH,
}

/// The place is free until the run moves the game's other archive there.
async fn check_place_taken_by_a_move(kept: &Kept) {
    // given
    let (mut env, directory) = shared_archive(kept, "both.zip", true).await;
    let moved = std::fs::read(directory.join("Old/other.zip")).unwrap();

    // when
    sort_and_purge(&mut env, kept).await;

    // then
    let place = format!("{}.zip", kept.place);
    assert_eq!(std::fs::read(directory.join(&place)).unwrap(), moved);
    let expected = [("a.rom", "both.zip"), ("b.rom", &place)];
    let expected = expected.map(|(rom, path)| (rom.to_owned(), path.to_owned()));
    assert_eq!(rom_paths(&mut env, kept.name).await, expected);
    assert!(directory.join("both.zip").is_file());
}

crate::test_support::test_cases! { check_place_taken_by_a_move;
    test_place_taken_by_a_move: BEFORE_TRASH,
    test_place_taken_by_a_move_after_the_trash: AFTER_TRASH,
}

/// Nothing is in the way: the archive goes to the kept game's place, or stays there. The
/// ignored game's patch stays where it is, as it only moves along with the archive.
async fn check_place_free((kept, path): &(Kept, &str)) {
    // given
    let (mut env, directory) = shared_archive(kept, path, false).await;
    store_patch(&mut env, "a.ips", "a.rom").await;
    store_patch(&mut env, "c.ips", "c.rom").await;
    let place = format!("{}.zip", kept.place);
    let patch = match *path == place {
        true => "a.ips".to_owned(),
        false => format!("{}.ips", kept.place),
    };
    let mut from = (*path).to_owned();
    for _ in 0..2 {
        // when
        let output = sort_and_purge(&mut env, kept).await;

        // then
        let expected = [&place, &patch, "c.ips"].map(str::to_owned);
        assert_eq!(
            files(&directory),
            expected.into_iter().sorted().collect_vec()
        );
        let expected = ["a.rom", "b.rom"].map(|rom| (rom.to_owned(), place.clone()));
        assert_eq!(rom_paths(&mut env, kept.name).await, expected);
        let reason = format!("does not go to Trash: \"{}\" is kept", kept.name);
        let message = format!("\"Test System/{from}\" {reason}");
        assert_eq!(
            output.contains(&message),
            !from.starts_with("Trash"),
            "{output}"
        );
        from.clone_from(&place);

        // and the ignored game is still that, and has its ROM
        let system = env.system().await;
        assert_eq!(system.completion, Completion::Full as i64);
        for game in find_games_by_system_id(&mut env.connection, system.id).await {
            assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
            let is_ignored = game.sorting == Sorting::Ignored as i64;
            assert_eq!(is_ignored, game.name == IGNORED, "{}", game.name);
        }
    }
}

crate::test_support::test_cases! { check_place_free;
    test_place_free: (BEFORE_TRASH, "both.zip"),
    test_place_free_after_the_trash: (AFTER_TRASH, "both.zip"),
    test_at_the_place: (BEFORE_TRASH, "1G1R/Alpha (USA).zip"),
    test_at_the_place_after_the_trash: (AFTER_TRASH, "Zeta (USA).zip"),
    test_in_the_trash: (BEFORE_TRASH, "Trash/Beta (Europe).zip"),
    test_in_the_trash_after_the_trash: (AFTER_TRASH, "Trash/both.zip"),
}

/// Two games are kept, in two places: the run stops at the second one's, and no run takes
/// the archive to the trash for the third.
#[tokio::test]
async fn test_two_kept_games() {
    // given
    let mut env = TestEnv::new().await;
    let (elected, kept) = ("Alpha (USA)", "Zeta (Japan)");
    let games: [GameRoms; 3] = [
        (elected, &[("a.rom", b"a")]),
        (IGNORED, &[("c.rom", b"c")]),
        (kept, &[("z.rom", b"z")]),
    ];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    let roms: [(&str, &[u8]); 3] = [("a.rom", b"a"), ("c.rom", b"c"), ("z.rom", b"z")];
    store_archive(&mut env, "both.zip", &roms).await;
    let args = ["sort-roms", "-a", "-y", "-o", "US", "-r", "JP"];

    // when, then
    let error = env.run(&args).await.unwrap_err().to_string();
    assert!(error.contains("has already moved it"), "{error}");
    let (elected_place, kept_place) = ("1G1R/Alpha (USA).zip", "Zeta (Japan).zip");
    for place in [elected_place, kept_place, elected_place] {
        env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
        for (game, rom) in [(elected, "a.rom"), (kept, "z.rom")] {
            let expected = [(rom.to_owned(), place.to_owned())];
            assert_eq!(rom_paths(&mut env, game).await, expected);
        }
        env.run(&args).await.unwrap();
    }
}

/// The kept game is one of another system in the same folder.
async fn check_another_systems_game(is_archive: &bool) {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        (IGNORED, &[("c.rom", b"c")]),
        ("Zeta (USA)", &[("c.rom", b"c")]),
    ];
    let systems = ["Test System (A)", "Test System (B)"];
    let path = env.tmp_directory.join("c.rom");
    for (name, game) in systems.into_iter().zip(games) {
        env.import_games_dat(name, "20260101", &[game]).await;
        if !is_archive {
            std::fs::write(&path, b"c").unwrap();
            let path = path.to_str().unwrap();
            env.run(&["import-roms", "-u", "first", "-s", name, path])
                .await
                .unwrap();
        }
    }
    if *is_archive {
        store_archive(&mut env, "both.zip", &[("c.rom", b"c")]).await;
        // of both systems' games
        sqlx::query("UPDATE roms SET romfile_id = (SELECT id FROM romfiles)")
            .execute(&mut *env.connection)
            .await
            .unwrap();
    }
    let stored = env.single_romfile().await.path;

    // when
    env.run(&["sort-roms", "-s", systems[0], "-y", "-r", "US"])
        .await
        .unwrap();

    // then
    assert_eq!(env.single_romfile().await.path, stored);
}

crate::test_support::test_cases! { check_another_systems_game;
    test_another_systems_game: true,
    test_another_systems_game_and_a_loose_file: false,
}

/// Two games of the other system are ignored: one of them gets a copy, and the file itself
/// stays for the kept game.
#[tokio::test]
async fn test_another_systems_game_and_two_ignored_ones() {
    // given
    let mut env = TestEnv::new().await;
    let kept = "Zeta (USA)";
    let (first, second) = ("Test System (A)", "Test System (B)");
    let shared: &[(&str, &[u8])] = &[("c.rom", b"c")];
    env.import_games_dat(first, "20260101", &[(kept, shared)])
        .await;
    let games: [GameRoms; 2] = [(IGNORED, shared), ("Delta (Europe)", shared)];
    env.import_games_dat(second, "20260101", &games).await;
    let path = env.tmp_directory.join("c.rom");
    for name in [first, second, second] {
        std::fs::write(&path, b"c").unwrap();
        let path = path.to_str().unwrap();
        env.run(&["import-roms", "-u", "first", "-s", name, path])
            .await
            .unwrap();
    }
    assert_eq!(env.single_romfile().await.path, "Test System/c.rom");
    env.run(&["config", "-s", "GAME_SUBFOLDERS", "always"])
        .await
        .unwrap();
    let system = env.system().await;
    let directory = env.system_directory(&system).await;

    for _ in 0..2 {
        // when
        env.run(&["sort-roms", "-a", "-y", "-r", "US"])
            .await
            .unwrap();
        env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

        // then
        let place = format!("{kept}/c.rom");
        let expected = [("c.rom".to_owned(), place)];
        assert_eq!(rom_paths(&mut env, kept).await, expected);
        assert!(files(&directory).iter().eq([&expected[0].1]));
    }
}

/// A merged set, whose parent is ignored and its clones, which follow it, are kept.
#[tokio::test]
async fn test_merged_set() {
    // given
    let mut env = TestEnv::new().await;
    import_split_set(&mut env).await;
    let system = rebuild(&mut env.connection, &env.progress_bar, "MERGED").await;
    env.add_to_list("REGIONS_ALL_ARCADE", "clone", system.id)
        .await;

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    assert_merged(&mut env.connection, &system).await;
}

/// No game of the archive is kept: it goes to the trash.
#[tokio::test]
async fn test_no_kept_game() {
    // given
    let (mut env, _) = shared_archive(&BEFORE_TRASH, "both.zip", false).await;

    // when
    let error = env
        .run(&["sort-roms", "-a", "-y", "-r", "JP"])
        .await
        .unwrap_err();

    // then
    let error = error.to_string();
    assert!(error.contains("has already moved it"), "{error}");
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.path, "Test System/Trash/Alpha (USA).zip");
}
