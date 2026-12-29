use super::*;

const IGNORED: &str = "Beta (Europe)";

/// Where the kept game's archive is to go, before or after `Trash` in the list of moves.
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

/// An archive, `both.zip`, of a kept game and an ignored one, and the system's folder.
/// The kept game's second ROM is in it too, or in another one, `Old/other.zip`, which
/// goes first of the two as it was imported first.
async fn shared_archive(kept: &Kept, is_split: bool) -> (TestEnv, PathBuf) {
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
    store_archive(&mut env, "both.zip", &roms).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    (env, directory)
}

/// Sorts twice, each time emptying the trash: the archive is still where it was, and has
/// the kept game's ROMs.
async fn check_stays(env: &mut TestEnv, directory: &Path, kept: &Kept, warning: &str) {
    let archive = std::fs::read(directory.join("both.zip")).unwrap();
    let rows = rom_paths(env, kept.name).await;
    for _ in 0..2 {
        // when
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        env.run(&[&["sort-roms", "-a", "-y"], &kept.args[..]].concat())
            .await
            .unwrap();
        env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

        // then
        let output = term.contents();
        assert!(output.contains(warning), "{output}");
        let stored = std::fs::read(directory.join("both.zip"));
        assert!(stored.is_ok_and(|stored| stored == archive), "{output}");
        assert_eq!(rom_paths(env, kept.name).await, rows);
    }
}

async fn check_two_patches_for_one_place(kept: &Kept) {
    // given
    let (mut env, directory) = shared_archive(kept, false).await;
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
    let (mut env, directory) = shared_archive(kept, false).await;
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
    let (mut env, directory) = shared_archive(kept, true).await;
    let moved = std::fs::read(directory.join("Old/other.zip")).unwrap();

    // when
    env.run(&[&["sort-roms", "-a", "-y"], &kept.args[..]].concat())
        .await
        .unwrap();
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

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

/// Nothing is in the way: the archive goes to the kept game's place, and the run stops at
/// the other's.
async fn check_place_free(kept: &Kept) {
    // given
    let (mut env, _) = shared_archive(kept, false).await;

    // when
    let error = env
        .run(&[&["sort-roms", "-a", "-y"], &kept.args[..]].concat())
        .await
        .unwrap_err();

    // then
    let error = error.to_string();
    assert!(error.contains("has already moved it"), "{error}");
    let place = format!("{}.zip", kept.place);
    let expected = ["a.rom", "b.rom"].map(|rom| (rom.to_owned(), place.clone()));
    assert_eq!(rom_paths(&mut env, kept.name).await, expected);
}

crate::test_support::test_cases! { check_place_free;
    test_place_free: BEFORE_TRASH,
    test_place_free_after_the_trash: AFTER_TRASH,
}
