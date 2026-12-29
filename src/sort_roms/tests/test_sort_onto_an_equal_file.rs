use super::*;
use crate::test_support::snapshot;
use itertools::Itertools;
use sqlx::Connection;

const ALPHA: &str = "Alpha (USA)";
const BETA: &str = "Beta (Europe)";
const GAMMA: &str = "Gamma (Japan)";

/// The system's files, by their path in its folder.
async fn files(env: &mut TestEnv) -> Vec<String> {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    snapshot(&system_directory)
        .into_iter()
        .filter(|(path, ..)| path.is_file())
        .map(|(path, ..)| {
            let path = path.strip_prefix(&system_directory).unwrap();
            path.to_str().unwrap().to_owned()
        })
        .collect()
}

/// Sorts the library, checks where each game's file is, that every game is still
/// complete, and that sorting again changes nothing.
async fn sort_into(env: &mut TestEnv, regions: &[&str], expected: &[(&str, &str)]) {
    let args = [&["sort-roms", "-a", "-y"], regions].concat();
    env.run(&args).await.unwrap();
    assert_places(env, expected).await;
    let system = env.system().await;
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
    }
    let sorted = (env.rows().await, snapshot(&env.rom_directory));
    env.run(&args).await.unwrap();
    assert_eq!((env.rows().await, snapshot(&env.rom_directory)), sorted);
}

async fn purge(env: &mut TestEnv, kind: &str) {
    env.run(&["purge-roms", kind, "-y"]).await.unwrap();
}

#[tokio::test]
async fn test_folders_and_back() {
    // given two games with a copy each of the same file, in folders of their own
    let copies = [(ALPHA, "Alpha (USA)/1.rom"), (BETA, "Beta (Europe)/1.rom")];
    let (mut env, term) = library(&copies.map(|(game, path)| (game, "a", path))).await;

    // when they are no longer to have folders, then they share one
    let shared = [(ALPHA, "1.rom"), (BETA, "1.rom")];
    sort_into(&mut env, &[], &shared).await;
    assert_eq!(files(&mut env).await, ["1.rom", "Beta (Europe)/1.rom"]);
    let output = term.contents();
    assert!(
        output.contains(
            "\"Test System/Beta (Europe)/1.rom\" and \"Test System/1.rom\" have the same bytes, using the latter"
        ),
        "{output}"
    );

    // and when they are again, then the copy left over is used
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    sort_into(&mut env, &[], &copies).await;

    // and when it is purged, then no game had it
    env.set_string("GAME_SUBFOLDERS", "never", system.id).await;
    sort_into(&mut env, &[], &shared).await;
    purge(&mut env, "-o").await;
    assert_places(&mut env, &shared).await;
    assert_eq!(files(&mut env).await, ["1.rom"]);
}

/// The equal ones need not follow each other in the list of moves.
#[tokio::test]
async fn test_two_equal_files_and_another() {
    // given
    let (mut env, term) = library(&[
        (ALPHA, "a", "Alpha/1.rom"),
        (BETA, "b", "Beta/1.rom"),
        (GAMMA, "a", "Gamma/1.rom"),
    ])
    .await;

    // when, then
    let expected = [(ALPHA, "1.rom"), (BETA, "Beta/1.rom"), (GAMMA, "1.rom")];
    sort_into(&mut env, &[], &expected).await;
    let output = term.contents();
    assert!(
        output.contains("1.rom\" is already taken, leaving \"Test System/Beta/1.rom\""),
        "{output}"
    );
    purge(&mut env, "-o").await;
    assert_places(&mut env, &expected).await;
}

/// Two of the games share one of the files, whichever goes first.
async fn check_shared_file(folders: &[&str; 3]) {
    // given
    let paths = folders.map(|folder| format!("{folder}/1.rom"));
    let (mut env, _) = library(&[
        (ALPHA, "a", &paths[0]),
        (BETA, "a", &paths[1]),
        (GAMMA, "a", &paths[2]),
    ])
    .await;

    // when, then
    let expected = [(ALPHA, "1.rom"), (BETA, "1.rom"), (GAMMA, "1.rom")];
    sort_into(&mut env, &[], &expected).await;
}

crate::test_support::test_cases! { check_shared_file;
    test_shared_file_first: ["Shared", "Own", "Shared"],
    test_shared_file_last: ["Own", "Shared", "Shared"],
}

/// The games that share a file go to other places, and the equal files there are used
/// before it is copied.
#[tokio::test]
async fn test_shared_file_and_a_file_in_each_place() {
    // given
    let delta = "Delta (USA)";
    let (mut env, _) = library(&[
        (ALPHA, "a", "1.rom"),
        (BETA, "a", "1.rom"),
        (GAMMA, "a", "Trash/1.rom"),
        (delta, "a", "1G1R/1.rom"),
    ])
    .await;

    // when, then
    let expected = [
        (ALPHA, "1G1R/1.rom"),
        (BETA, "Trash/1.rom"),
        (GAMMA, "1.rom"),
        (delta, "1G1R/1.rom"),
    ];
    sort_into(&mut env, &["-o", "US", "-r", "JP"], &expected).await;
}

/// The file at the first game's place is used for both, and the second's copy made
/// from it.
#[tokio::test]
async fn test_copy_of_the_file_that_is_used() {
    // given
    let (mut env, term) = library(&[
        (ALPHA, "a", "Old/1.rom"),
        (BETA, "a", "Old/1.rom"),
        (GAMMA, "a", "1.rom"),
    ])
    .await;

    // when, then
    let expected = [(ALPHA, "1G1R/1.rom"), (BETA, "1.rom"), (GAMMA, "1.rom")];
    sort_into(&mut env, &["-o", "US", "-r", "EU", "JP"], &expected).await;
    let output = term.contents();
    assert!(!output.contains("already taken"), "{output}");
}

/// A shared file and another are in each other's place, and the copy the shared one
/// was to give is made from the other.
#[tokio::test]
async fn test_swap_with_a_shared_file() {
    // given
    let (mut env, term) = library(&[
        (ALPHA, "a", "1.rom"),
        (BETA, "a", "1.rom"),
        (GAMMA, "a", "1G1R/1.rom"),
    ])
    .await;

    // when, then
    let expected = [
        (ALPHA, "1G1R/1.rom"),
        (BETA, "Trash/1.rom"),
        (GAMMA, "1.rom"),
    ];
    sort_into(&mut env, &["-o", "US", "-r", "JP"], &expected).await;
    let output = term.contents();
    assert!(!output.contains("already taken"), "{output}");
}

/// A file that goes to the place of a copy goes first, and none is made.
#[tokio::test]
async fn test_no_copy_beside_a_move() {
    // given
    let (mut env, _) = library(&[
        (ALPHA, "a", "1.rom"),
        (BETA, "a", "1.rom"),
        (GAMMA, "a", "Old/1.rom"),
    ])
    .await;

    // when, then
    let expected = [
        (ALPHA, "1G1R/1.rom"),
        (BETA, "1.rom"),
        (GAMMA, "1G1R/1.rom"),
    ];
    sort_into(&mut env, &["-o", "US", "JP", "-r", "EU"], &expected).await;
    assert_eq!(files(&mut env).await, ["1.rom", "1G1R/1.rom"]);
}

#[tokio::test]
async fn test_known_file() {
    // given a file at the place of an equal one, and of a third to move
    let (mut env, term) = library(&[
        (ALPHA, "a", "1.rom"),
        (GAMMA, "a", "1G1R/1.rom"),
        (BETA, "b", "Old/1.rom"),
    ])
    .await;

    // when, then
    let expected = [
        (ALPHA, "1G1R/1.rom"),
        (BETA, "Trash/1.rom"),
        (GAMMA, "1G1R/1.rom"),
    ];
    sort_into(&mut env, &["-o", "US", "JP"], &expected).await;
    let output = term.contents();
    assert!(!output.contains("already taken"), "{output}");
}

/// Two files in each other's place, as another 1G1R region leaves them, exchange
/// their games: emptying the trash never takes the 1G1R one's.
#[tokio::test]
async fn test_swap() {
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "1G1R/1.rom"), (BETA, "a", "Trash/1.rom")]).await;

    // when, then
    let args = ["-o", "EU"];
    let expected = [(ALPHA, "Trash/1.rom"), (BETA, "1G1R/1.rom")];
    sort_into(&mut env, &args, &expected).await;
    for _ in 0..2 {
        purge(&mut env, "-t").await;
        assert_places(&mut env, &expected[1..]).await;
        env.run(&["sort-roms", "-a", "-y", "-o", "EU"])
            .await
            .unwrap();
    }
    assert_eq!(files(&mut env).await, ["1G1R/1.rom"]);
}

/// Wherever three equal files are, one sort has each game's at its place: also when
/// each has the place of the next, as after `-o US -r JP` and then `-o EU -r US`.
#[tokio::test]
async fn test_every_order() {
    for start in ["1G1R/1.rom", "1.rom", "Trash/1.rom", "Old/1.rom"]
        .into_iter()
        .permutations(3)
    {
        let (mut env, term) = library(&[
            (ALPHA, "a", start[0]),
            (BETA, "a", start[1]),
            (GAMMA, "a", start[2]),
        ])
        .await;
        let expected = [
            (ALPHA, "1G1R/1.rom"),
            (BETA, "1.rom"),
            (GAMMA, "Trash/1.rom"),
        ];
        sort_into(&mut env, &["-o", "US", "-r", "EU"], &expected).await;
        let output = term.contents();
        assert!(!output.contains("already taken"), "{start:?}: {output}");
    }
}

/// An equal file that is to move and can't is shared, its patch beside it, until its
/// place is free.
#[tokio::test]
async fn test_file_that_can_not_make_way() {
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "Old/1.rom"), (BETA, "a", "1G1R/1.rom")]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let place = system_directory.join("Trash/1.rom");
    std::fs::create_dir(place.parent().unwrap()).unwrap();
    std::fs::write(&place, b"b").unwrap();
    add_patches(&mut env, &[(BETA, "1G1R/1.ips")]).await;

    // when, then
    let args = ["-o", "US"];
    let expected = [(ALPHA, "1G1R/1.rom"), (BETA, "1G1R/1.rom")];
    sort_into(&mut env, &args, &expected).await;
    assert!(system_directory.join("1G1R/1.ips").is_file());

    // and when its place is free, then the other game gets a copy there
    std::fs::remove_file(&place).unwrap();
    let expected = [(ALPHA, "1G1R/1.rom"), (BETA, "Trash/1.rom")];
    sort_into(&mut env, &args, &expected).await;
    assert_eq!(
        files(&mut env).await,
        ["1G1R/1.rom", "Old/1.rom", "Trash/1.ips", "Trash/1.rom"]
    );
}

/// The equal file at the place of a copy is to move and can't: the games share it.
#[tokio::test]
async fn test_shared_file_and_one_that_can_not_make_way() {
    // given
    let (mut env, _) = library(&[
        (ALPHA, "a", "1.rom"),
        (BETA, "a", "1.rom"),
        (GAMMA, "a", "1G1R/1.rom"),
    ])
    .await;
    let system = env.system().await;
    let trash = env.system_directory(&system).await.join("Trash");
    std::fs::create_dir(&trash).unwrap();
    std::fs::write(trash.join("1.rom"), b"b").unwrap();

    // when, then
    let expected = [
        (ALPHA, "1G1R/1.rom"),
        (BETA, "1.rom"),
        (GAMMA, "1G1R/1.rom"),
    ];
    sort_into(&mut env, &["-o", "US", "-r", "EU"], &expected).await;
}

/// The elected game can't get its copy: it has the file that is used for the other
/// game, not the one in the trash.
#[tokio::test]
async fn test_no_place_for_the_copy_of_a_file_in_the_trash() {
    // given
    let (mut env, _) = library(&[
        (ALPHA, "a", "Trash/1.rom"),
        (BETA, "a", "Trash/1.rom"),
        (GAMMA, "a", "1.rom"),
    ])
    .await;
    let system = env.system().await;
    let one = env.system_directory(&system).await.join("1G1R");
    std::fs::create_dir(&one).unwrap();
    std::fs::write(one.join("1.rom"), b"b").unwrap();

    // when, then
    let expected = [(ALPHA, "1.rom"), (BETA, "1.rom"), (GAMMA, "1.rom")];
    sort_into(&mut env, &["-o", "US", "-r", "EU", "JP"], &expected).await;
    purge(&mut env, "-t").await;
    assert_places(&mut env, &expected).await;
}

/// The file at the place is no longer the one the database has: its size tells
/// nothing.
#[tokio::test]
async fn test_damaged_file() {
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "Old/1.rom"), (BETA, "a", "1.rom")]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    std::fs::write(system_directory.join("1.rom"), b"x").unwrap();
    let before = (env.rows().await, snapshot(&env.rom_directory));

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    assert_eq!((env.rows().await, snapshot(&env.rom_directory)), before);
}

/// Purging one of the two would take the other's file.
#[cfg(unix)]
#[tokio::test]
async fn test_symlink_to_the_file() {
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "Old/1.rom"), (BETA, "a", "1.rom")]).await;
    let system = env.system().await;
    let place = env.system_directory(&system).await.join("1.rom");
    std::fs::remove_file(&place).unwrap();
    std::os::unix::fs::symlink("Old/1.rom", &place).unwrap();

    // when, then
    let expected = [(ALPHA, "Old/1.rom"), (BETA, "1.rom")];
    sort_into(&mut env, &[], &expected).await;
    purge(&mut env, "-o").await;
    assert_places(&mut env, &expected).await;
}

/// Another run has moved one of the files, or given the ROM another one, meanwhile.
#[tokio::test]
async fn test_changed_since() {
    // given
    let (mut env, _) = library(&[
        (ALPHA, "a", "1.rom"),
        (BETA, "a", "Old/1.rom"),
        (GAMMA, "a", "Other/1.rom"),
    ])
    .await;
    let romfiles = env.romfiles().await;
    let mut moved = env.romfiles().await.remove(1);
    moved.path = "Test System/moved.rom".to_owned();
    let before = env.rows().await;
    let roms = find_roms_by_romfile_id(&mut env.connection, romfiles[0].id).await;

    // when, then
    for (from, to, expected) in [
        (&romfiles[0], &moved, false),
        (&romfiles[1], &romfiles[2], true),
    ] {
        let linked = link_roms(&mut env.connection, &[roms[0].id], from, to).await;
        assert_eq!(linked.unwrap(), expected);
        assert_eq!(env.rows().await, before);
    }
}

/// Gives the ROMs of these games a patch each, at these places, holding their names.
async fn add_patches(env: &mut TestEnv, patches: &[(&str, &str)]) -> Vec<i64> {
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let mut romfile_ids = vec![];
    for (game, path) in patches {
        let path = system_directory.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, game).unwrap();
        let romfile_id = CommonRomfile::from_path(&path)
            .unwrap()
            .create(
                &mut env.connection,
                &env.progress_bar,
                RomfileType::Patch,
                Some(system.id),
            )
            .await
            .unwrap();
        let mut roms = env.roms_with_romfiles(&system).await;
        for rom in &mut roms {
            if find_game_by_id(&mut env.connection, rom.game_id).await.name == *game {
                create_patch(&mut env.connection, game, 0, rom.id, romfile_id).await;
            }
        }
        romfile_ids.push(romfile_id);
    }
    romfile_ids
}

/// A patched ROM in `Trash`, elected since, and an equal one of another game at its
/// place in `1G1R`.
async fn patched_swap(patches: &[(&str, &str)]) -> (TestEnv, Vec<i64>) {
    let (mut env, _) = library(&[(ALPHA, "a", "1G1R/1.rom"), (BETA, "a", "Trash/1.rom")]).await;
    let romfile_ids = add_patches(&mut env, patches).await;
    (env, romfile_ids)
}

#[tokio::test]
async fn test_patches_follow_their_roms() {
    // given
    let patches = [(ALPHA, "1G1R/1.ips"), (BETA, "Trash/1.xdelta")];
    let (mut env, ids) = patched_swap(&patches).await;

    // when
    let expected = [(ALPHA, "Trash/1.rom"), (BETA, "1G1R/1.rom")];
    sort_into(&mut env, &["-o", "EU"], &expected).await;

    // then
    for (id, (game, path)) in ids
        .iter()
        .zip([(ALPHA, "Trash/1.ips"), (BETA, "1G1R/1.xdelta")])
    {
        let romfile = find_romfile_by_id(&mut env.connection, *id).await;
        assert_eq!(romfile.path, format!("Test System/{path}"));
        assert_eq!(
            std::fs::read_to_string(env.romfile_path(&romfile)).unwrap(),
            game
        );
    }
    purge(&mut env, "-t").await;
    assert_places(&mut env, &expected[1..]).await;
    assert_eq!(files(&mut env).await, ["1G1R/1.rom", "1G1R/1.xdelta"]);
}

/// As a run cut short leaves them: the patch has moved, and its ROM is still to be
/// linked.
#[tokio::test]
async fn test_patch_already_moved() {
    // given
    let (mut env, _) = patched_swap(&[(BETA, "1G1R/1.bps")]).await;

    // when, then
    let expected = [(ALPHA, "Trash/1.rom"), (BETA, "1G1R/1.rom")];
    sort_into(&mut env, &["-o", "EU"], &expected).await;
    assert_eq!(
        files(&mut env).await,
        ["1G1R/1.bps", "1G1R/1.rom", "Trash/1.rom"]
    );
}

/// Another run moves the ROM's file while it is compared with the one at its place, as
/// a conversion does, without its patch: the patch waits for the next run.
#[tokio::test]
async fn test_patch_of_a_file_moved_meanwhile() {
    // given
    let (mut env, _) = library(&[(ALPHA, "a", "Old/1.rom"), (GAMMA, "a", "1G1R/1.rom")]).await;
    add_patches(&mut env, &[(ALPHA, "Old/1.ips")]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let database: String = sqlx::query_scalar("SELECT file FROM pragma_database_list")
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;
    let [from, to] = ["Old/1.rom", "Old/moved.rom"].map(|path| system_directory.join(path));
    term.on_text("Computing sha1", move || {
        std::fs::rename(from, to).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let store = async move {
            let mut other = SqliteConnection::connect(&database).await.unwrap();
            sqlx::query("UPDATE romfiles SET path = ? WHERE path = ?")
                .bind("Test System/Old/moved.rom")
                .bind("Test System/Old/1.rom")
                .execute(&mut other)
                .await
                .unwrap();
        };
        std::thread::spawn(move || runtime.block_on(store))
            .join()
            .unwrap();
    });

    // when
    let args = ["-o", "US", "JP"];
    let error = env
        .run(&[&["sort-roms", "-a", "-y"], &args[..]].concat())
        .await
        .unwrap_err();

    // then
    assert!(
        error.to_string().contains("has already moved it"),
        "{error}"
    );
    assert_eq!(
        files(&mut env).await,
        ["1G1R/1.rom", "Old/1.ips", "Old/moved.rom"]
    );

    // and when, then
    let expected = [(ALPHA, "1G1R/1.rom"), (GAMMA, "1G1R/1.rom")];
    sort_into(&mut env, &args, &expected).await;
    assert_eq!(
        files(&mut env).await,
        ["1G1R/1.ips", "1G1R/1.rom", "Old/moved.rom"]
    );
}

/// The two patches would each need the other's place: all stay.
#[tokio::test]
async fn test_patches_in_each_others_place() {
    // given
    let patches = [(ALPHA, "1G1R/1.ips"), (BETA, "Trash/1.ips")];
    let (mut env, _) = patched_swap(&patches).await;
    let before = files(&mut env).await;

    // when, then
    let expected = [(ALPHA, "1G1R/1.rom"), (BETA, "Trash/1.rom")];
    sort_into(&mut env, &["-o", "EU"], &expected).await;
    assert_eq!(files(&mut env).await, before);
}

/// Two games share a file, each with a patch that would be `1G1R/1.ips`: all stay,
/// whether or not an equal file is there for the ROM.
async fn check_two_patches_for_one_place(has_equal_file: &bool) {
    // given
    let mut games = vec![(ALPHA, "a", "Old/1.rom"), (BETA, "a", "Old/1.rom")];
    if *has_equal_file {
        games.push((GAMMA, "a", "1G1R/1.rom"));
    }
    let (mut env, term) = library(&games).await;
    add_patches(&mut env, &[(ALPHA, "Old/1.ips"), (BETA, "1.ips")]).await;
    let before = files(&mut env).await;

    // when, then
    let expected: Vec<(&str, &str)> = games.iter().map(|&(game, _, path)| (game, path)).collect();
    sort_into(&mut env, &["-o", "US", "EU", "JP"], &expected).await;
    assert_eq!(files(&mut env).await, before);
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    for (game, path) in [(ALPHA, "Old/1.ips"), (BETA, "1.ips")] {
        let patch = std::fs::read_to_string(system_directory.join(path)).unwrap();
        assert_eq!(patch, game);
    }
    let output = term.contents();
    assert!(
        output.contains("leaving \"Test System/Old/1.rom\" and its patches where they are"),
        "{output}"
    );
}

crate::test_support::test_cases! { check_two_patches_for_one_place;
    test_two_patches_for_one_place: false,
    test_two_patches_beside_an_equal_file: true,
}

/// The file at the place of a copy is to move as well, once the copy's patch has left
/// the place of its own: it stays for the game of the copy, and gives one instead.
#[tokio::test]
async fn test_file_that_waits_for_the_patch_of_a_copy() {
    // given
    let (mut env, _) = library(&[
        (ALPHA, "a", "1G1R/1.rom"),
        (BETA, "a", "1G1R/1.rom"),
        (GAMMA, "a", "Trash/1.rom"),
    ])
    .await;
    add_patches(&mut env, &[(BETA, "1.ips"), (GAMMA, "Old/1.ips")]).await;

    // when, then
    let expected = [
        (ALPHA, "1G1R/1.rom"),
        (BETA, "Trash/1.rom"),
        (GAMMA, "1.rom"),
    ];
    sort_into(&mut env, &["-o", "US", "-r", "JP"], &expected).await;
    assert_eq!(
        files(&mut env).await,
        ["1.ips", "1.rom", "1G1R/1.rom", "Trash/1.ips", "Trash/1.rom"]
    );
}

/// The file with the same bytes is to move as well, before or after the first one, but
/// its extension is not its ROM's: it is not copied, so all stay.
#[tokio::test]
async fn test_equal_file_of_another_extension() {
    for (rom_name, image_name) in [("c.rom", "a.iso"), ("a.rom", "c.iso")] {
        // given
        let mut env = TestEnv::new().await;
        let games: [GameRoms; 3] = [
            (ALPHA, &[("b.rom", b"same")]),
            (BETA, &[(image_name, b"same")]),
            (GAMMA, &[(rom_name, b"other")]),
        ];
        let directory = flat_library(&mut env, &games).await;
        for (from, to) in [
            (rom_name, "moving"),
            ("b.rom", rom_name),
            (image_name, "b.rom"),
            ("moving", image_name),
        ] {
            misplace(&mut env, &directory, from, to).await;
        }

        // when, then
        let expected = [(ALPHA, rom_name), (BETA, "b.rom"), (GAMMA, image_name)];
        sort_into(&mut env, &[], &expected).await;
    }
}
