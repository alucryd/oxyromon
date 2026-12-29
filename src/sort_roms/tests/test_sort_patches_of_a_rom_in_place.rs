use super::*;

const SORTED: &str = "Already sorted, nothing to do";

/// Alpha's file is at its place, and its patch and the delta are in the trash: the game
/// was ignored, and the run stopped at the file, which was away.
async fn patch_in_trash() -> (TestEnv, PathBuf) {
    let (mut env, _) = library(&[(ALPHA, "a", "1.rom")]).await;
    import_patch(&mut env, ALPHA, "1.rom", b'b').await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::remove_file(directory.join("1.rom")).unwrap();
    env.run(&["sort-roms", "-a", "-y", "-r", "JP"])
        .await
        .unwrap_err();
    std::fs::write(directory.join("1.rom"), "a").unwrap();
    assert_files(&mut env, &["1.rom", "Trash/1.flux", "Trash/1.ips"]).await;
    (env, directory)
}

/// Sorting again changes nothing, and neither does emptying the trash.
async fn assert_sorted(env: &mut TestEnv, options: &[&str], expected: &[&str]) {
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
    let output = sort(env, options).await;
    assert!(output.contains(SORTED), "{output}");
    assert!(!output.contains("Trash"), "{output}");
    assert_files(env, expected).await;
}

/// A patch stayed as its place was taken. Then the ROM needs no move any more: the patch
/// and its delta come back once their place is free. The ignored game that shares the ROM
/// gets a copy in the trash, which is not the file the patch goes to.
async fn check_game_that_stays(has_directory: &bool) {
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "1.rom"), (BETA, "a", "1.rom")]).await;
    let system = env.system().await;
    if *has_directory {
        let old = env.system_directory(&system).await;
        let own = env.rom_directory.join("Own");
        env.set_system_rom_directory(&system, &own).await;
        let new = env.system_directory(&system).await;
        std::fs::create_dir_all(new.parent().unwrap()).unwrap();
        std::fs::rename(old, &new).unwrap();
        env.rom_directory = own;
    }
    let directory = env.system_directory(&system).await;
    import_patch(&mut env, ALPHA, "1.rom", b'b').await;
    let patches = ["1.flux", "1.ips"].map(|name| std::fs::read(directory.join(name)).unwrap());
    sort(&mut env, &["-r", "JP"]).await;
    for path in ["1G1R/1.rom", "1.ips"] {
        write_users(&directory.join(path));
    }
    sort(&mut env, &["-o", "US", "-r", "EU"]).await;
    let mut expected = vec![
        "1.ips",
        "1.rom",
        "1G1R/1.rom",
        "Trash/1.flux",
        "Trash/1.ips",
    ];
    assert_files(&mut env, &expected).await;
    let options = ["-r", "US"];
    expected.push("Trash/1.rom");

    for _ in 0..2 {
        // when
        let output = sort(&mut env, &options).await;

        // then
        assert_files(&mut env, &expected).await;
        assert_eq!(std::fs::read(directory.join("1.ips")).unwrap(), USERS);
        assert!(
            output.contains("1.ips\" is already taken, leaving \"Test System/Trash/1.ips\""),
            "{output}"
        );
    }

    // and when
    std::fs::remove_file(directory.join("1.ips")).unwrap();
    let output = sort(&mut env, &options).await;

    // then
    for name in ["1.flux", "1.ips"] {
        assert!(output.contains(&format!("\"{name}\" → ")), "{output}");
    }
    assert!(!output.contains(SORTED), "{output}");
    expected = vec!["1.flux", "1.ips", "1.rom", "1G1R/1.rom", "Trash/1.rom"];
    assert_files(&mut env, &expected).await;
    expected.pop();
    let moved = ["1.flux", "1.ips"].map(|name| std::fs::read(directory.join(name)).unwrap());
    assert_eq!(moved, patches);
    assert_sorted(&mut env, &options, &expected).await;
}

crate::test_support::test_cases! { check_game_that_stays;
    test_game_that_stays: false,
    test_game_that_stays_in_a_directory_of_its_own: true,
}

/// Only the patch of an ignored game got to the trash, and the game is kept again.
#[tokio::test]
async fn test_game_kept_again() {
    // given
    let (mut env, _) = patch_in_trash().await;

    // when
    sort(&mut env, &["-r", "US"]).await;

    // then
    let expected = ["1.flux", "1.ips", "1.rom"];
    assert_files(&mut env, &expected).await;
    assert_sorted(&mut env, &["-r", "US"], &expected).await;
}

/// The web UI shows the patch as restored, to where it then goes, and its message counts it
/// as moved, not as skipped too.
#[cfg(feature = "server")]
#[tokio::test]
async fn test_reviewed_sort() {
    use crate::sort_roms::plan::{Destination, plan, sort_reviewed};
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "1.rom")]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::create_dir(directory.join("Trash")).unwrap();
    store_patch(&mut env, "Trash/1.ips", "1.rom").await;
    let matches = subcommand().get_matches_from(["sort-roms", "-a", "-y"]);

    // when
    let plan = plan(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap();

    // then
    assert_files(&mut env, &["1.rom", "Trash/1.ips"]).await;
    let [planned] = &plan.systems[0].moves[..] else {
        panic!("{plan:?}");
    };
    assert_eq!(planned.release, ALPHA);
    assert_eq!(planned.from, "Test System/Trash/1.ips");
    assert_eq!(planned.to, "Test System/1.ips");
    assert_eq!(planned.destination, Destination::System);
    assert!(planned.restored);

    // and when
    let message = sort_reviewed(
        &mut env.connection,
        &matches,
        &env.progress_bar,
        &plan.fingerprint,
    )
    .await
    .unwrap();

    // then
    assert_files(&mut env, &["1.ips", "1.rom"]).await;
    assert_eq!(message, "1 file moved");
}

/// The delta stayed in the trash when its patch left it: it follows once the ROM is at
/// its place, as it would hold its name there for good.
#[tokio::test]
async fn test_delta_alone() {
    // given
    let (mut env, _) = library_in_trash().await;
    sort(&mut env, &["-o", "US", "-r", "EU"]).await;
    let expected = ["1.ips", "1.rom", "1G1R/1.rom", "Trash/1.flux"];
    assert_files(&mut env, &expected).await;

    // when
    sort(&mut env, &["-r", "US", "EU"]).await;

    // then
    let expected = ["1.flux", "1.ips", "1.rom", "1G1R/1.rom"];
    assert_files(&mut env, &expected).await;
    assert_sorted(&mut env, &["-r", "US", "EU"], &expected).await;
}

/// The delta's patch is neither in the trash nor beside the ROM: only the delta moves, and
/// the summary says no more than that.
#[tokio::test]
async fn test_delta_of_a_patch_that_is_elsewhere() {
    // given
    let (mut env, directory) = library_in_trash().await;
    let patch = find_trashed(&mut env, "1.ips").await;
    sort(&mut env, &["-o", "US", "-r", "EU"]).await;
    std::fs::create_dir(directory.join("Old")).unwrap();
    std::fs::rename(directory.join("1.ips"), directory.join("Old/1.ips")).unwrap();
    let (path, size) = ("Test System/Old/1.ips", patch.size as u64);
    update_romfile(&mut env.connection, patch.id, path, size, patch.system_id)
        .await
        .unwrap();

    // when
    let output = sort(&mut env, &["-r", "US", "EU"]).await;

    // then
    assert!(output.contains("1.flux"), "{output}");
    assert!(!output.contains("1.ips"), "{output}");
    let expected = ["1.flux", "1.rom", "1G1R/1.rom", "Old/1.ips"];
    assert_files(&mut env, &expected).await;
}

/// The delta's place is taken, but not the patch's: the patch goes without it.
#[tokio::test]
async fn test_place_of_the_delta_taken() {
    // given
    let (mut env, directory) = patch_in_trash().await;
    write_users(&directory.join("1.flux"));

    for _ in 0..2 {
        // when
        let output = sort(&mut env, &[]).await;
        env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

        // then
        let expected = ["1.flux", "1.ips", "1.rom", "Trash/1.flux"];
        assert_files(&mut env, &expected).await;
        assert_eq!(std::fs::read(directory.join("1.flux")).unwrap(), USERS);
        assert!(
            output.contains("1.flux\" is already taken, leaving \"Test System/Trash/1.flux\""),
            "{output}"
        );
    }
}

/// A recipe goes with its files, or stays with them if the place of one is taken.
#[tokio::test]
async fn test_recipe() {
    // given
    let (mut env, directory) = patch_in_trash().await;
    store_recipe(&mut env, &directory).await;
    write_users(&directory.join("1/a.bin"));

    for _ in 0..2 {
        // when
        let output = sort(&mut env, &[]).await;

        // then
        let expected = [
            "1.flux",
            "1.ips",
            "1.rom",
            "1/a.bin",
            "Trash/1.toml",
            "Trash/1/a.bin",
        ];
        assert_files(&mut env, &expected).await;
        assert!(output.contains("1/a.bin\" is already taken"), "{output}");
    }

    // and when
    std::fs::remove_file(directory.join("1/a.bin")).unwrap();
    sort(&mut env, &[]).await;

    // then
    let expected = ["1.flux", "1.ips", "1.rom", "1.toml", "1/a.bin"];
    assert_files(&mut env, &expected).await;
    assert_sorted(&mut env, &[], &expected).await;
}

/// A link or a file of the user's is where the recipe's folder would go: the recipe stays,
/// with a warning, also if one of its files is named as a recipe is.
#[cfg(unix)]
#[tokio::test]
async fn test_recipe_folder_that_is_no_folder() {
    for is_link in [true, false] {
        // given
        let (mut env, directory) = patch_in_trash().await;
        store_recipe(&mut env, &directory).await;
        store_payload(&mut env, &directory, "b.toml").await;
        let elsewhere = env.tmp_directory.join("elsewhere");
        std::fs::create_dir(&elsewhere).unwrap();
        let place = directory.join("1");
        match is_link {
            true => std::os::unix::fs::symlink(&elsewhere, &place).unwrap(),
            false => write_users(&place),
        }

        for _ in 0..2 {
            // when
            let output = sort(&mut env, &[]).await;

            // then
            for path in ["1.ips", "Trash/1.toml", "Trash/1/a.bin", "Trash/1/b.toml"] {
                assert!(directory.join(path).is_file(), "{path}: {output}");
            }
            assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
            let warning = "leaving \"Test System/Trash/1/a.bin\" in Trash";
            assert!(output.contains(warning), "{output}");
        }

        // and when
        std::fs::remove_file(&place).unwrap();
        sort(&mut env, &[]).await;

        // then
        let expected = ["1.flux", "1.ips", "1.rom", "1.toml", "1/a.bin", "1/b.toml"];
        assert_files(&mut env, &expected).await;
        assert_sorted(&mut env, &[], &expected).await;
    }
}

/// A recipe that lacks a file it needs stays, and does not stop the sort.
#[tokio::test]
async fn test_recipe_without_its_file() {
    // given
    let (mut env, directory) = patch_in_trash().await;
    store_recipe(&mut env, &directory).await;
    std::fs::remove_file(directory.join("Trash/1/a.bin")).unwrap();

    for round in 0..2 {
        // when
        let output = sort(&mut env, &[]).await;

        // then
        let expected = ["1.flux", "1.ips", "1.rom", "Trash/1.toml"];
        assert_eq!(files(&directory).keys().collect_vec(), expected);
        assert_eq!(output.contains(SORTED), round == 1, "{output}");
    }
}

/// A recipe outside the trash needs a file in a folder of that name: neither moves.
#[tokio::test]
async fn test_recipe_with_a_folder_named_trash() {
    // given
    let (mut env, directory) = patch_in_trash().await;
    store_recipe(&mut env, &directory).await;
    let moves = [("1.toml", "1.toml"), ("1/a.bin", "1/Trash/a.bin")];
    for (from, to) in moves {
        let row = find_trashed(&mut env, from).await;
        let path = directory.join(to);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::rename(env.romfile_path(&row), &path).unwrap();
        let path = env.stored_path(&path);
        update_romfile(&mut env.connection, row.id, &path, 7, row.system_id)
            .await
            .unwrap();
    }

    for round in 0..2 {
        // when
        let output = sort(&mut env, &[]).await;

        // then
        let expected = ["1.flux", "1.ips", "1.rom", "1.toml", "1/Trash/a.bin"];
        assert_files(&mut env, &expected).await;
        assert!(!output.contains("a.bin"), "{output}");
        assert_eq!(output.contains(SORTED), round == 1, "{output}");
    }
}

/// A patch deleted by hand is left out, and so is its delta, which is of no use alone.
#[tokio::test]
async fn test_patch_that_is_gone() {
    // given
    let (mut env, directory) = patch_in_trash().await;
    std::fs::remove_file(directory.join("Trash/1.ips")).unwrap();

    // when
    let output = sort(&mut env, &[]).await;

    // then
    assert!(output.contains(SORTED), "{output}");
    let expected = ["1.rom", "Trash/1.flux"];
    assert_eq!(files(&directory).keys().collect_vec(), expected);
}

/// Beta is ignored, but its archive is also Alpha's, and stays: Beta's patch belongs in
/// the trash, and Alpha's does not.
#[tokio::test]
async fn test_ignored_game() {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [(ALPHA, &[("a.rom", b"a")]), (BETA, &[("b.rom", b"b")])];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    let roms: [(&str, &[u8]); 2] = [("a.rom", b"a"), ("b.rom", b"b")];
    store_archive(&mut env, "Alpha (USA).zip", &roms).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::create_dir(directory.join("Trash")).unwrap();
    store_patch(&mut env, "Trash/a.ips", "a.rom").await;
    store_patch(&mut env, "Trash/b.bps", "b.rom").await;

    // when
    sort(&mut env, &["-r", "US"]).await;

    // then
    let expected = ["Alpha (USA).ips", "Alpha (USA).zip", "Trash/b.bps"];
    assert_files(&mut env, &expected).await;
}

/// The game is ignored, and its file is where it belongs: so is its patch.
#[tokio::test]
async fn test_ignored_game_in_the_trash() {
    // given
    let (mut env, _) = library_in_trash().await;

    // when
    let output = sort(&mut env, &["-r", "JP"]).await;

    // then
    assert!(output.contains(SORTED), "{output}");
    let expected = ["1G1R/1.rom", "Trash/1.flux", "Trash/1.ips", "Trash/1.rom"];
    assert_files(&mut env, &expected).await;
}

/// The file has other bytes than its ROMs, so it stays in the trash, and the patch too.
#[tokio::test]
async fn test_file_in_the_trash() {
    // given
    let (mut env, directory) = library_in_trash().await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    write_users(&directory.join("Trash/1.rom"));

    // when
    let output = sort(&mut env, &["-r", "US", "EU"]).await;

    // then
    let expected = ["1G1R/1.rom", "Trash/1.flux", "Trash/1.ips", "Trash/1.rom"];
    assert_files(&mut env, &expected).await;
    assert!(output.contains("leaving it where it is"), "{output}");
    assert!(output.contains(SORTED), "{output}");
}

/// Two patches in the trash that would get one name: only the first moves.
#[tokio::test]
async fn test_two_patches_for_one_place() {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 1] = [(ALPHA, &[("a.rom", b"a"), ("b.rom", b"b")])];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    let roms: [(&str, &[u8]); 2] = [("a.rom", b"a"), ("b.rom", b"b")];
    store_archive(&mut env, "Alpha (USA).zip", &roms).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::create_dir(directory.join("Trash")).unwrap();
    store_patch(&mut env, "Trash/a.ips", "a.rom").await;
    store_patch(&mut env, "Trash/b.ips", "b.rom").await;

    // when
    let output = sort(&mut env, &[]).await;

    // then
    let expected = ["Alpha (USA).ips", "Alpha (USA).zip", "Trash/b.ips"];
    assert_files(&mut env, &expected).await;
    assert!(
        output.contains("leaving \"Test System/Trash/b.ips\""),
        "{output}"
    );
}

/// Gamma's patch is where Alpha's belongs, and leaves with its ROM in the same run.
#[tokio::test]
async fn test_place_that_becomes_free() {
    // given
    let (mut env, directory) = with_gamma("1.ips", "1.sfc").await;

    // when
    sort(&mut env, &["-o", "JP", "-r", "US"]).await;

    // then
    let expected = ["1.ips", "1.rom", "1G1R/1.ips", "1G1R/1.sfc"];
    assert_files(&mut env, &expected).await;
    assert_eq!(std::fs::read(directory.join("1.ips")).unwrap(), b"1.rom");
}

/// Gamma's patch is to go where Alpha's would: it goes first, as its ROM would stay
/// without it.
#[tokio::test]
async fn test_place_another_move_needs() {
    // given
    let (mut env, directory) = with_gamma("Old/1.ips", "Old/1.sfc").await;

    // when
    let output = sort(&mut env, &[]).await;

    // then
    let expected = ["1.ips", "1.rom", "1.sfc", "Trash/1.ips"];
    assert_files(&mut env, &expected).await;
    assert_eq!(std::fs::read(directory.join("1.ips")).unwrap(), b"1.sfc");
    assert!(output.contains("is already taken"), "{output}");
}

/// Alpha's file is at its place with its patch in the trash, and Gamma's file and its
/// patch are at these paths.
async fn with_gamma(patch: &str, rom: &str) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        (ALPHA, &[("1.rom", b"a")]),
        ("Gamma (Japan)", &[("1.sfc", b"c")]),
    ];
    let directory = flat_library(&mut env, &games).await;
    for folder in ["Old", "Trash"] {
        std::fs::create_dir(directory.join(folder)).unwrap();
    }
    if rom != "1.sfc" {
        misplace(&mut env, &directory, "1.sfc", rom).await;
    }
    store_patch(&mut env, "Trash/1.ips", "1.rom").await;
    store_patch(&mut env, patch, "1.sfc").await;
    (env, directory)
}
