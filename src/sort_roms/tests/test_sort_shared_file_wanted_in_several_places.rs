use super::*;
use crate::test_support::write_zip;

/// Two games that list the same file.
const ALPHA: GameRoms = ("Alpha", &[("1.bin", b"same"), ("a.cue", b"a")]);
const BETA: GameRoms = ("Beta", &[("1.bin", b"same"), ("b.cue", b"b")]);
/// Their files, each game's in its folder.
const IN_FOLDERS: &[(&str, &[u8])] = &[
    ("Alpha/1.bin", b"same"),
    ("Alpha/a.cue", b"a"),
    ("Beta/1.bin", b"same"),
    ("Beta/b.cue", b"b"),
];

/// Two such games, the second in a preferred region, and the first ignored for it.
const IGNORED: GameRoms = ("Alpha (Japan)", ALPHA.1);
const KEPT: GameRoms = ("Zeta (USA)", BETA.1);

/// The library of [`flat_library`], once `GAME_SUBFOLDERS` puts each game in a folder.
async fn library_for_folders(games: &[GameRoms<'_>]) -> (TestEnv, PathBuf) {
    let mut env = TestEnv::new().await;
    let directory = flat_library(&mut env, games).await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    (env, directory)
}

/// The completion of each game, by name.
async fn completions(env: &mut TestEnv) -> Vec<i64> {
    let mut games = find_games(&mut env.connection).await;
    games.sort_by(|a, b| a.name.cmp(&b.name));
    games.iter().map(|game| game.completion).collect()
}

/// Where the `1.bin` of `game_name` is.
async fn shared_path(env: &mut TestEnv, game_name: &str) -> String {
    let mut paths = rom_paths(env, game_name).await;
    let (name, path) = paths.remove(0);
    assert_eq!(name, "1.bin");
    path
}

/// Runs `purge-roms --trash`, and checks that `game_name` still has its `1.bin`, at
/// `path`.
async fn assert_kept_by_purge(env: &mut TestEnv, directory: &Path, game_name: &str, path: &str) {
    env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
    assert_eq!(shared_path(env, game_name).await, path);
    assert_eq!(std::fs::read(directory.join(path)).unwrap(), b"same");
}

#[tokio::test]
async fn test_folder_per_game() {
    // given
    let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
    assert_eq!(env.romfiles().await.len(), 3);

    // when, then each has its own
    let output = sort_into(&mut env, &directory, IN_FOLDERS).await;
    assert_eq!(output.matches("(copy)").count(), 1, "{output}");
    assert!(output.contains("Beta/1.bin\" (copy)"), "{output}");
    assert_eq!(env.romfiles().await.len(), 4);
    for name in ["Alpha", "Beta"] {
        assert_eq!(shared_path(&mut env, name).await, format!("{name}/1.bin"));
    }
}

/// The file stays where one of the games wants it.
#[tokio::test]
async fn test_regions() {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 4] = [
        ("Alpha (Japan)", ALPHA.1),
        ("Beta (Europe)", BETA.1),
        ("Delta (France)", &[("1.bin", b"same"), ("d.cue", b"d")]),
        ("Gamma (USA)", &[("1.bin", b"same"), ("c.cue", b"c")]),
    ];
    let directory = flat_library(&mut env, &games).await;
    let system = env.system().await;
    env.add_to_list("REGIONS_ONE", "US", system.id).await;
    env.add_to_list("REGIONS_ALL", "EU", system.id).await;
    env.add_to_list("REGIONS_ALL", "FR", system.id).await;

    // when, then those that want it there still share it
    let output = sort_into(
        &mut env,
        &directory,
        &[
            ("1.bin", b"same"),
            ("1G1R/1.bin", b"same"),
            ("1G1R/c.cue", b"c"),
            ("Trash/1.bin", b"same"),
            ("Trash/a.cue", b"a"),
            ("b.cue", b"b"),
            ("d.cue", b"d"),
        ],
    )
    .await;
    assert_eq!(output.matches("(copy)").count(), 2, "{output}");
    assert_eq!(env.romfiles().await.len(), 7);
}

/// Discs in one folder still share the file, which is not read, let alone copied.
#[tokio::test]
async fn test_one_folder() {
    // given
    let games = [("Game (Disc 1)", ALPHA.1), ("Game (Disc 2)", BETA.1)];
    let (mut env, directory) = library_for_folders(&games).await;
    std::fs::write(directory.join("1.bin"), b"else").unwrap();

    // when, then
    let output = sort_into(
        &mut env,
        &directory,
        &[
            ("Game/1.bin", b"else"),
            ("Game/a.cue", b"a"),
            ("Game/b.cue", b"b"),
        ],
    )
    .await;
    assert!(!output.contains("matches none"), "{output}");
    assert_eq!(env.romfiles().await.len(), 3);
}

/// The second game's file replaced the first one's: the first lacks it, rather than
/// look complete with the second's.
#[tokio::test]
async fn test_replaced_file() {
    // given
    let beta = (
        "Beta",
        &[("1.bin", b"beta".as_slice()), ("b.cue", b"b")][..],
    );
    let (mut env, directory) = library_for_folders(&[ALPHA, beta]).await;

    // when
    let output = sort_into(
        &mut env,
        &directory,
        &[
            ("Alpha/a.cue", b"a"),
            ("Beta/1.bin", b"beta"),
            ("Beta/b.cue", b"b"),
        ],
    )
    .await;

    // then
    assert!(
        output.contains("\"Alpha\" now misses \"1.bin\""),
        "{output}"
    );
    assert_eq!(output.matches("Sorting \"").count(), 1, "{output}");
    assert_eq!(output.matches("Wanted:").count(), 1, "{output}");
    assert!(output.contains("1.bin (Alpha)"), "{output}");
    assert_eq!(
        completions(&mut env).await,
        [Completion::Partial as i64, Completion::Full as i64]
    );
}

/// What the first game lacks is known even if the run then fails.
#[tokio::test]
async fn test_replaced_file_and_failed_move() {
    // given a file where the first game's folder goes
    let beta = (
        "Beta",
        &[("1.bin", b"beta".as_slice()), ("b.cue", b"b")][..],
    );
    let (mut env, directory) = library_for_folders(&[ALPHA, beta]).await;
    std::fs::write(directory.join("Alpha"), b"in the way").unwrap();
    assert_eq!(completions(&mut env).await, [Completion::Full as i64; 2]);
    assert_eq!(env.system().await.completion, Completion::Full as i64);
    // and sorting states that the run does not change
    sqlx::query("UPDATE games SET sorting = ?")
        .bind(Sorting::AllRegions as i64)
        .execute(&mut *env.connection)
        .await
        .unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap_err();

    // then
    assert_eq!(
        completions(&mut env).await,
        [Completion::Partial as i64, Completion::Full as i64]
    );
    assert_eq!(env.system().await.completion, Completion::Partial as i64);
}

/// The preferred release lost its file to the other, which makes 1G1R instead, in
/// the same run.
#[tokio::test]
async fn test_replaced_file_of_the_preferred_release() {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        ("Game (USA)", ALPHA.1),
        ("Game (Europe)", &[("1.bin", b"europe"), ("b.cue", b"b")]),
    ];
    let directory = flat_library(&mut env, &games).await;
    let system = env.system().await;
    env.set_bool("INFER_CLONES", true, system.id).await;
    env.add_to_list("REGIONS_ONE", "US", system.id).await;
    env.add_to_list("REGIONS_ONE", "EU", system.id).await;

    // when, then
    sort_into(
        &mut env,
        &directory,
        &[
            ("1G1R/1.bin", b"europe"),
            ("1G1R/b.cue", b"b"),
            ("Trash/a.cue", b"a"),
        ],
    )
    .await;
}

/// A file whose header the hashes of a system with [`add_header`] leave out.
const HEADERED: &[u8] = b"NES0123456789ABCsame";

/// Gives `system` the header of [`HEADERED`].
async fn add_header(env: &mut TestEnv, system: &System) {
    for query in [
        "INSERT INTO headers (name, version, size, system_id) VALUES ('Test', '1', 16, ?)",
        "INSERT INTO rules (start_byte, hex_value, header_id)
         SELECT 0, '4E4553', id FROM headers WHERE system_id = ?",
    ] {
        sqlx::query(query)
            .bind(system.id)
            .execute(&mut *env.connection)
            .await
            .unwrap();
    }
}

/// Two systems with one folder share a file, which only one of them lists without its
/// header: sorting that one leaves the other's game its file.
#[tokio::test]
async fn test_file_shared_with_another_system() {
    // given
    let mut env = TestEnv::new().await;
    let (without_header, whole) = ("Test System (Headerless)", "Test System (Whole)");
    let shared: &[(&str, &[u8])] = &[("1.bin", b"same")];
    let games: [GameRoms; 2] = [("Alpha", shared), ("Beta", shared)];
    env.import_games_dat(without_header, "20260101", &games)
        .await;
    let system = env.system().await;
    add_header(&mut env, &system).await;
    env.import_games_dat(whole, "20260101", &[("Gamma", &[("1.bin", HEADERED)])])
        .await;
    let path = env.tmp_directory.join("1.bin");
    for name in [without_header, without_header, whole] {
        std::fs::write(&path, HEADERED).unwrap();
        let path = path.to_str().unwrap();
        env.run(&["import-roms", "-u", "first", "-s", name, path])
            .await
            .unwrap();
    }
    assert_eq!(env.romfiles().await.len(), 1);
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;

    // when
    env.run(&["sort-roms", "-s", without_header, "-y"])
        .await
        .unwrap();

    // then
    let systems = find_systems(&mut env.connection).await;
    let other = systems.iter().find(|system| system.name == whole).unwrap();
    let roms = env.roms_with_romfiles(other).await;
    assert_eq!(roms.len(), 1);
    let romfile = find_romfile_by_id(&mut env.connection, roms[0].romfile_id.unwrap()).await;
    assert_eq!(std::fs::read(env.romfile_path(&romfile)).unwrap(), HEADERED);
    for name in ["Alpha", "Beta"] {
        assert_eq!(shared_path(&mut env, name).await, format!("{name}/1.bin"));
    }
}

/// The file has a header that the DAT's hashes leave out.
#[tokio::test]
async fn test_header() {
    // given
    let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
    let system = env.system().await;
    add_header(&mut env, &system).await;
    std::fs::write(directory.join("1.bin"), HEADERED).unwrap();

    // when, then
    sort_into(
        &mut env,
        &directory,
        &[
            ("Alpha/1.bin", HEADERED),
            ("Alpha/a.cue", b"a"),
            ("Beta/1.bin", HEADERED),
            ("Beta/b.cue", b"b"),
        ],
    )
    .await;
    assert_eq!(env.romfiles().await.len(), 4);
}

/// A damaged file is left to check-roms: nothing tells whose it is.
#[tokio::test]
async fn test_damaged_file() {
    // given
    let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
    std::fs::write(directory.join("1.bin"), b"else").unwrap();

    // when
    let output = sort_into(
        &mut env,
        &directory,
        &[
            ("1.bin", b"else"),
            ("Alpha/a.cue", b"a"),
            ("Beta/b.cue", b"b"),
        ],
    )
    .await;

    // then
    assert!(output.contains("matches none of the 2 ROMs"), "{output}");
}

/// Nothing tells whether a file is that of a ROM without a hash: it does not make
/// the file match when the other's hash says it is damaged.
#[tokio::test]
async fn test_rom_without_hash() {
    for (data, damaged) in [(b"else", true), (b"same", false)] {
        // given
        let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
        std::fs::write(directory.join("1.bin"), data).unwrap();
        sqlx::query(
            "UPDATE roms SET crc = NULL, md5 = NULL, sha1 = NULL
             WHERE name = '1.bin' AND game_id = (SELECT id FROM games WHERE name = 'Alpha')",
        )
        .execute(&mut *env.connection)
        .await
        .unwrap();

        // when, then no game loses it
        let mut expected: Vec<(&str, &[u8])> = vec![("Alpha/a.cue", b"a"), ("Beta/b.cue", b"b")];
        let places: &[&str] = match damaged {
            true => &["1.bin"],
            false => &["Alpha/1.bin", "Beta/1.bin"],
        };
        expected.extend(places.iter().map(|path| (*path, &data[..])));
        let output = sort_into(&mut env, &directory, &expected).await;
        assert_eq!(output.contains("matches none"), damaged, "{output}");
        for name in ["Alpha", "Beta"] {
            assert_eq!(rom_paths(&mut env, name).await.len(), 2);
        }
    }
}

/// A file that can't be read may be a good one: it stops nothing, stays out of the
/// trash, and is sorted once it can.
#[cfg(unix)]
#[tokio::test]
async fn test_unreadable_file() {
    use std::os::unix::fs::PermissionsExt;

    // given
    let mut env = TestEnv::new().await;
    let directory = flat_library(&mut env, &[IGNORED, KEPT]).await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    env.add_to_list("REGIONS_ALL", "US", system.id).await;
    let shared = directory.join("1.bin");
    let set_mode = |mode| std::fs::set_permissions(&shared, PermissionsExt::from_mode(mode));
    set_mode(0o000).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    let output = term.contents();
    assert!(output.contains("1.bin\" can't be read ("), "{output}");
    assert!(shared.is_file());
    assert!(directory.join("Trash/Alpha (Japan)/a.cue").is_file());
    assert!(directory.join("Zeta (USA)/b.cue").is_file());

    // and when, then
    set_mode(0o644).unwrap();
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    assert_kept_by_purge(&mut env, &directory, "Zeta (USA)", "Zeta (USA)/1.bin").await;
}

/// The game that wants the file outside the trash gets it, an ignored one the copy:
/// the first keeps it, whatever stops the run from putting it in its folder.
#[tokio::test]
async fn test_ignored_game() {
    for (in_trash_folder, taken) in [(false, true), (false, false), (true, true)] {
        // given another file where the kept game's file goes, or where its folder does,
        // and a library that may itself be in a folder called Trash
        let mut env = TestEnv::new().await;
        let games = [IGNORED, KEPT];
        env.import_games_dat("Test System", "20260101", &games)
            .await;
        let system = env.system().await;
        env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
        env.add_to_list("REGIONS_ALL", "US", system.id).await;
        if in_trash_folder {
            let rom_directory = env.sibling_directory("Trash");
            env.set_system_rom_directory(&system, &rom_directory).await;
        }
        let directory = put_flat(&mut env, &games).await;
        let folder = directory.join("Zeta (USA)");
        let in_the_way = match taken {
            true => {
                std::fs::create_dir(&folder).unwrap();
                folder.join("1.bin")
            }
            false => folder,
        };
        std::fs::write(&in_the_way, b"mine").unwrap();

        // when
        let result = env.run(&["sort-roms", "-a", "-y"]).await;

        // then
        assert_eq!(result.is_ok(), taken);
        assert_kept_by_purge(&mut env, &directory, "Zeta (USA)", "1.bin").await;

        // and when, then
        std::fs::remove_file(&in_the_way).unwrap();
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        assert_kept_by_purge(&mut env, &directory, "Zeta (USA)", "Zeta (USA)/1.bin").await;
    }
}

/// The file is in the trash, where one game still wants it: it leaves it for the
/// other, and a copy takes its place.
#[tokio::test]
async fn test_file_in_the_trash() {
    // given
    let mut env = TestEnv::new().await;
    let directory = flat_library(&mut env, &[IGNORED, KEPT]).await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    env.add_to_list("REGIONS_ALL", "US", system.id).await;
    let trashed = "Trash/Alpha (Japan)/1.bin";
    misplace(&mut env, &directory, "1.bin", trashed).await;
    let romfiles = env.romfiles().await;
    let shared = romfiles.iter().find(|file| file.path.ends_with(trashed));
    let shared_id = shared.unwrap().id;

    // when
    sort_into(
        &mut env,
        &directory,
        &[
            (trashed, b"same"),
            ("Trash/Alpha (Japan)/a.cue", b"a"),
            ("Zeta (USA)/1.bin", b"same"),
            ("Zeta (USA)/b.cue", b"b"),
        ],
    )
    .await;

    // then
    let romfile = find_romfile_by_id(&mut env.connection, shared_id).await;
    assert_eq!(romfile.path, "Test System/Zeta (USA)/1.bin");
}

/// An earlier run stopped after it put a copy in the first game's folder, before
/// it stored its row, and the file is in the second's already.
#[tokio::test]
async fn test_half_sorted() {
    // given
    let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
    std::fs::create_dir(directory.join("Alpha")).unwrap();
    std::fs::write(directory.join("Alpha/1.bin"), b"same").unwrap();
    misplace(&mut env, &directory, "1.bin", "Beta/1.bin").await;

    // when, then
    let output = sort_into(&mut env, &directory, IN_FOLDERS).await;
    assert!(output.contains("Alpha/1.bin\" (copy)"), "{output}");
    assert_eq!(env.romfiles().await.len(), 4);
}

/// The copy for the second game cannot be made: the file, in the first one's folder,
/// stays linked to both for the next run.
#[tokio::test]
async fn test_failed_copy() {
    // given a file where the second game's folder goes
    let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
    std::fs::write(directory.join("Beta"), b"in the way").unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap_err();

    // then
    for name in ["Alpha", "Beta"] {
        assert_eq!(shared_path(&mut env, name).await, "Alpha/1.bin");
    }
    assert_eq!(env.romfiles().await.len(), 3);

    // and when, then
    std::fs::remove_file(directory.join("Beta")).unwrap();
    sort_into(&mut env, &directory, IN_FOLDERS).await;
    assert_eq!(env.romfiles().await.len(), 4);
}

/// Another file has the place of the copy for the second game.
#[tokio::test]
async fn test_copy_onto_another_file() {
    // given
    let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
    std::fs::create_dir(directory.join("Beta")).unwrap();
    std::fs::write(directory.join("Beta/1.bin"), b"mine").unwrap();

    // when
    let output = sort_into(
        &mut env,
        &directory,
        &[
            ("Alpha/1.bin", b"same"),
            ("Alpha/a.cue", b"a"),
            ("Beta/1.bin", b"mine"),
            ("Beta/b.cue", b"b"),
        ],
    )
    .await;

    // then
    assert!(
        output.contains("Beta/1.bin\" is already taken, not copying"),
        "{output}"
    );
    assert_eq!(shared_path(&mut env, "Beta").await, "Alpha/1.bin");

    // and when, then
    std::fs::remove_file(directory.join("Beta/1.bin")).unwrap();
    sort_into(&mut env, &directory, IN_FOLDERS).await;
    assert_eq!(env.romfiles().await.len(), 4);
}

/// The second game's folder is a link to the system's, where the file stays as its
/// place in the first one's is taken: a copy would replace the file itself.
#[cfg(unix)]
#[tokio::test]
async fn test_copy_onto_the_file() {
    // given
    let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
    std::os::unix::fs::symlink(".", directory.join("Beta")).unwrap();
    std::fs::create_dir(directory.join("Alpha")).unwrap();
    std::fs::write(directory.join("Alpha/1.bin"), b"mine").unwrap();

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    assert_eq!(std::fs::read(directory.join("1.bin")).unwrap(), b"same");
    assert_eq!(env.romfiles().await.len(), 3);
    for name in ["Alpha", "Beta"] {
        assert_eq!(shared_path(&mut env, name).await, "1.bin");
    }

    // and when
    std::fs::remove_file(directory.join("Alpha/1.bin")).unwrap();
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then
    for name in ["Alpha", "Beta"] {
        let path = directory.join(name).join("1.bin");
        assert_eq!(std::fs::read(path).unwrap(), b"same", "{name}");
    }
    assert_eq!(env.romfiles().await.len(), 4);
}

/// A patch of the second game's ROM goes with the copy.
#[tokio::test]
async fn test_patch() {
    // given
    let (mut env, directory) = library_for_folders(&[ALPHA, BETA]).await;
    let system = env.system().await;
    let patch = directory.join("1.ips");
    std::fs::write(&patch, b"patch").unwrap();
    let romfile_id = CommonRomfile::from_path(&patch)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Patch,
            Some(system.id),
        )
        .await
        .unwrap();
    let rom_id: i64 = sqlx::query_scalar(
        "SELECT roms.id FROM roms JOIN games ON games.id = roms.game_id
         WHERE roms.name = '1.bin' AND games.name = 'Beta'",
    )
    .fetch_one(&mut *env.connection)
    .await
    .unwrap();
    create_patch(&mut env.connection, "patch", 0, rom_id, romfile_id).await;

    // when, then
    let mut expected = IN_FOLDERS.to_vec();
    expected.push(("Beta/1.ips", b"patch"));
    sort_into(&mut env, &directory, &expected).await;
}

/// An archive that holds the ROMs of both games is none of them, and is not copied.
#[tokio::test]
async fn test_archive() {
    // given
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [("Alpha", &[("a.bin", b"a")]), ("Beta", &[("b.bin", b"b")])];
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    let directory = env.system_directory(&system).await;
    std::fs::create_dir_all(&directory).unwrap();
    let archive = directory.join("both.zip");
    write_zip(
        &archive,
        &[("a.bin", b"a"), ("b.bin", b"b")],
        zip::CompressionMethod::Stored,
    );
    let mut roms = vec![];
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        roms.extend(find_roms_by_game_id_no_parents(&mut env.connection, game.id).await);
    }
    create_or_update_romfile(
        &mut env.connection,
        &env.progress_bar,
        &archive,
        &roms.iter().collect::<Vec<_>>(),
        Some(system.id),
    )
    .await
    .unwrap();

    // when
    let error = env.run(&["sort-roms", "-a", "-y"]).await.unwrap_err();

    // then it is in one folder, still both games'
    assert!(error.to_string().contains("already moved it"), "{error}");
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.path, "Test System/Alpha/Alpha.zip");
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 2);
    assert!(!directory.join("Beta").exists());
}

#[test]
fn test_rom_itself() {
    for (path, rom_name, custom_extension, expected) in [
        ("Game/1.bin", "1.bin", None, true),
        ("Game/1.BIN", "1.bin", None, true),
        ("Game/track", "track", None, true),
        ("Game/title.cia", "title.cia", None, true),
        ("Game.nes", "1.bin", Some("nes"), true),
        ("Game.nes", "1.bin", None, false),
        ("Game.cia", "00000000", None, false),
        ("Game.psv", "Game.vci", None, false),
        ("Game.zip", "Game.zip", None, false),
        ("Game.CHD", "Game.chd", None, false),
    ] {
        assert_eq!(
            is_rom_itself(Path::new(path), rom_name, custom_extension),
            expected,
            "{path}, {rom_name}"
        );
    }
}
