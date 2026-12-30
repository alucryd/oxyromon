use super::*;
use crate::rebuild_roms::merged_set::*;
use crate::sort_roms::plan::{Destination, plan, sort_reviewed};
use crate::test_support::snapshot;

const USA: &str = "Game (USA)";
const EUROPE: &str = "Game (Europe)";
const JAPAN: &str = "Game (Japan)";
const BETA: &str = "Game (Europe) (Beta)";

/// One game in four releases, grouped by title, that the settings elect a US or
/// a European release of.
async fn releases(names: &[&str]) -> TestEnv {
    let mut env = TestEnv::new().await;
    let files: Vec<String> = names.iter().map(|name| format!("{name}.rom")).collect();
    let roms: Vec<[(&str, &[u8]); 1]> = files
        .iter()
        .map(|file| [(file.as_str(), file.as_bytes())])
        .collect();
    let games: Vec<GameRoms> = names
        .iter()
        .zip(&roms)
        .map(|(name, roms)| (*name, &roms[..]))
        .collect();
    env.import_games_dat("Test System", "20260101", &games)
        .await;
    for file in &files {
        let path = env.tmp_directory.join(file);
        std::fs::write(&path, file).unwrap();
        env.import_roms(&[&path]).await;
    }
    let id = env.system().await.id;
    env.set_bool("INFER_CLONES", true, id).await;
    for region in ["US", "EU"] {
        env.add_to_list("REGIONS_ONE", region, id).await;
    }
    env
}

async fn planned(env: &mut TestEnv) -> SortPlan {
    let matches = subcommand().get_matches_from(["sort-roms", "-a", "-y"]);
    plan(&mut env.connection, &matches, &env.progress_bar)
        .await
        .unwrap()
}

async fn apply(env: &mut TestEnv, reviewed: &str) -> Result<String> {
    let matches = subcommand().get_matches_from(["sort-roms", "-a", "-y"]);
    sort_reviewed(&mut env.connection, &matches, &env.progress_bar, reviewed).await
}

/// Each release's destination and why.
fn outcomes(plan: &SortPlan) -> BTreeMap<&str, (Destination, &str)> {
    plan.systems
        .iter()
        .flat_map(|system| &system.moves)
        .map(|m| (m.release.as_str(), (m.destination, m.why.as_str())))
        .collect()
}

async fn sortings(env: &mut TestEnv) -> Vec<(String, i64, i64)> {
    let system = env.system().await;
    find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .map(|game| (game.name, game.sorting, game.completion))
        .collect()
}

#[tokio::test]
async fn test_plan_writes_nothing_then_applies() {
    let mut env = releases(&[USA, EUROPE, JAPAN, BETA]).await;
    let id = env.system().await.id;
    env.add_to_list("REGIONS_ALL", "JP", id).await;
    env.add_to_list("DISCARD_RELEASES", "Beta", id).await;
    let files = snapshot(&env.rom_directory);
    let before = sortings(&mut env).await;

    let plan = planned(&mut env).await;

    // the Japanese release is where it belongs
    assert_eq!(plan.systems[0].unchanged, 1);
    assert_eq!(
        outcomes(&plan),
        BTreeMap::from([
            (
                USA,
                (
                    Destination::OneRegion,
                    "Picked for 1G1R: the best release by your preferences"
                )
            ),
            (
                EUROPE,
                (
                    Destination::Trash,
                    "\"Game (USA)\" was picked for 1G1R, and All Regions lists none of this release's regions"
                )
            ),
            (
                BETA,
                (
                    Destination::Trash,
                    "Discard Releases lists its release status"
                )
            ),
        ])
    );
    assert_eq!(snapshot(&env.rom_directory), files);
    assert_eq!(sortings(&mut env).await, before);

    let message = apply(&mut env, &plan.fingerprint).await.unwrap();
    assert_eq!(message, "3 files moved");
    let planned: Vec<String> = plan.systems[0].moves.iter().map(|m| m.to.clone()).collect();
    for path in planned {
        assert!(env.rom_directory.join(&path).is_file(), "{path}");
    }

    // a rule changed before the Trash is emptied brings a release back
    env.add_to_list("REGIONS_ALL", "EU", id).await;
    let plan = super::plan::plan(
        &mut env.connection,
        &subcommand().get_matches_from(["sort-roms", "-a", "-y"]),
        &env.progress_bar,
    )
    .await
    .unwrap();
    let [restored] = plan.systems[0].moves.as_slice() else {
        panic!("{:?}", plan.systems);
    };
    assert_eq!(restored.release, EUROPE);
    assert!(restored.restored);
    apply(&mut env, &plan.fingerprint).await.unwrap();
    assert!(env.rom_directory.join(&restored.to).is_file());
}

/// With a preferred release missing, the next one is elected, unless strict.
#[tokio::test]
async fn test_missing_preferred_release() {
    let mut env = releases(&[USA, EUROPE]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::remove_file(directory.join("Game (USA).rom")).unwrap();
    env.run(&["purge-roms", "-m", "-y"]).await.unwrap();

    assert_eq!(
        outcomes(&planned(&mut env).await)[EUROPE],
        (
            Destination::OneRegion,
            "Picked for 1G1R. \"Game (USA)\" ranks higher, but you don't have it"
        )
    );

    env.set_bool("REGIONS_ONE_STRICT", true, system.id).await;
    assert_eq!(
        outcomes(&planned(&mut env).await)[EUROPE],
        (
            Destination::Trash,
            "\"Game (USA)\" was picked for 1G1R, though you don't have it, and All Regions lists none of this release's regions"
        )
    );
}

/// The paths and whether each is a copy.
fn placed(plan: &SortPlan) -> Vec<(&str, &str, bool)> {
    let moves = plan.systems.iter().flat_map(|system| &system.moves);
    moves
        .map(|m| (m.from.as_str(), m.to.as_str(), m.copy))
        .collect()
}

/// A file games share and want in two places is moved to one and copied to the other.
#[tokio::test]
async fn test_copy_of_a_shared_file() {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        ("Alpha", &[("1.bin", b"same"), ("a.cue", b"a")]),
        ("Beta", &[("1.bin", b"same"), ("b.cue", b"b")]),
    ];
    let directory = flat_library(&mut env, &games).await;
    let id = env.system().await.id;
    env.set_string("GAME_SUBFOLDERS", "always", id).await;

    let plan = planned(&mut env).await;

    assert_eq!(
        placed(&plan),
        [
            ("Test System/1.bin", "Test System/Alpha/1.bin", false),
            ("Test System/a.cue", "Test System/Alpha/a.cue", false),
            ("Test System/Alpha/1.bin", "Test System/Beta/1.bin", true),
            ("Test System/b.cue", "Test System/Beta/b.cue", false),
        ]
    );
    assert_eq!(plan.systems[0].unchanged, 0);
    let message = apply(&mut env, &plan.fingerprint).await.unwrap();
    assert_eq!(message, "3 files moved, 1 file copied");
    for path in ["Alpha/1.bin", "Beta/1.bin"] {
        assert_eq!(std::fs::read(directory.join(path)).unwrap(), b"same");
    }
}

/// A file that is another game's leaves this one incomplete: the plan counts on it,
/// but only the sort writes it.
#[tokio::test]
async fn test_replaced_file() {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        ("Alpha", &[("1.bin", b"alpha"), ("a.cue", b"a")]),
        ("Beta", &[("1.bin", b"beta"), ("b.cue", b"b")]),
    ];
    flat_library(&mut env, &games).await;
    let id = env.system().await.id;
    env.set_string("GAME_SUBFOLDERS", "always", id).await;
    let before = sortings(&mut env).await;

    let plan = planned(&mut env).await;

    assert_eq!(
        placed(&plan),
        [
            ("Test System/a.cue", "Test System/Alpha/a.cue", false),
            ("Test System/1.bin", "Test System/Beta/1.bin", false),
            ("Test System/b.cue", "Test System/Beta/b.cue", false),
        ]
    );
    assert_eq!(sortings(&mut env).await, before);
    apply(&mut env, &plan.fingerprint).await.unwrap();
    assert_ne!(sortings(&mut env).await, before);
}

/// With no region kept, a game of no preferred region goes to the Trash.
#[tokio::test]
async fn test_no_region_kept() {
    let mut env = releases(&[JAPAN]).await;
    assert_eq!(
        outcomes(&planned(&mut env).await)[JAPAN],
        (
            Destination::Trash,
            "Neither 1G1R Regions nor All Regions lists its regions"
        )
    );
}

/// Nothing moves when a setting or a file changed since the review.
#[tokio::test]
async fn test_stale_plan() {
    let mut env = releases(&[USA, EUROPE]).await;
    let id = env.system().await.id;
    let plan = planned(&mut env).await;
    env.add_to_list("REGIONS_ALL", "EU", id).await;
    let files = snapshot(&env.rom_directory);
    let before = sortings(&mut env).await;

    let error = apply(&mut env, &plan.fingerprint).await.unwrap_err();

    assert!(
        error.to_string().contains("since you reviewed this sort"),
        "{error}"
    );
    assert_eq!(snapshot(&env.rom_directory), files);
    assert_eq!(sortings(&mut env).await, before);
}

/// All systems are planned together, and a file whose place is taken is counted
/// as left.
#[tokio::test]
async fn test_all_systems_and_left_file() {
    let mut env = releases(&[USA]).await;
    let system = env.system().await;
    let one_region = env.system_directory(&system).await.join("1G1R");
    env.import_games_dat(
        "Other System",
        "1",
        &[("Other", &[("Other.rom", b"other")])],
    )
    .await;
    let plan = planned(&mut env).await;
    let names: Vec<&str> = plan.systems.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
    std::fs::create_dir_all(&one_region).unwrap();
    std::fs::write(one_region.join("Game (USA).rom"), b"another file").unwrap();

    let message = apply(&mut env, &plan.fingerprint).await.unwrap();

    assert_eq!(
        message,
        "0 files moved, 1 skipped as another file has the place"
    );
}

/// When a move fails, the error still counts the file left before it.
#[tokio::test]
async fn test_failed_move_after_a_left_file() {
    let mut env = releases(&[USA, JAPAN]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let plan = planned(&mut env).await;
    std::fs::create_dir_all(directory.join("1G1R")).unwrap();
    std::fs::write(directory.join("1G1R/Game (USA).rom"), b"another file").unwrap();
    std::fs::remove_file(directory.join("Game (Japan).rom")).unwrap();

    let error = apply(&mut env, &plan.fingerprint).await.unwrap_err();

    assert_eq!(
        error.to_string(),
        "0 files moved, 1 skipped as another file has the place, then one failed"
    );
}

/// A file two games share and want in one place is one move, with the reason of each.
#[tokio::test]
async fn test_shared_file_names_every_game() {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        ("Alpha (USA)", &[("1.bin", b"same")]),
        ("Beta (Europe)", &[("1.bin", b"same")]),
    ];
    flat_library(&mut env, &games).await;
    let id = env.system().await.id;
    for region in ["US", "EU"] {
        env.add_to_list("REGIONS_ONE", region, id).await;
    }

    let plan = planned(&mut env).await;

    let [shared] = plan.systems[0].moves.as_slice() else {
        panic!("{:?}", plan.systems);
    };
    assert_eq!(shared.release, "Alpha (USA)");
    let [other] = shared.shared_with.as_slice() else {
        panic!("{shared:?}");
    };
    assert_eq!(other.name, "Beta (Europe)");
    assert_eq!(
        other.why,
        "Picked for 1G1R: the best release by your preferences"
    );
}

/// The state of a game whose files are missing is part of the review, with files to
/// move or not.
#[tokio::test]
async fn test_state_of_a_missing_game() {
    let mut env = releases(&[USA, JAPAN]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::remove_file(directory.join("Game (Japan).rom")).unwrap();
    env.run(&["purge-roms", "-m", "-y"]).await.unwrap();
    let before = planned(&mut env).await;
    assert_eq!(before.systems[0].moves.len(), 1);
    assert_eq!(before.systems[0].changed_games, 2);

    env.add_to_list("REGIONS_ALL", "JP", system.id).await;

    let after = planned(&mut env).await;
    assert_eq!(after.systems[0].moves, before.systems[0].moves);
    assert_ne!(after.fingerprint, before.fingerprint);
    assert!(apply(&mut env, &before.fingerprint).await.is_err());

    // once the files are in place, the state alone is applied
    apply(&mut env, &after.fingerprint).await.unwrap();
    env.run(&[
        "config",
        "--system",
        "Test System",
        "--remove",
        "REGIONS_ALL",
        "JP",
    ])
    .await
    .unwrap();
    let plan = planned(&mut env).await;
    assert_eq!(plan.systems[0].moves, []);
    assert_eq!(plan.systems[0].changed_games, 1);
    apply(&mut env, &plan.fingerprint).await.unwrap();
    assert_eq!(planned(&mut env).await.systems[0].changed_games, 0);
}

/// Turning clone stubs on or off is part of the review, even with no file to move.
#[tokio::test]
async fn test_clone_stubs() {
    let mut env = TestEnv::new().await;
    import_split_set(&mut env).await;
    let system = rebuild(&mut env.connection, &env.progress_bar, "MERGED").await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
    let stub = env.system_directory(&system).await.join("Test Clone 1.zip");
    let without = planned(&mut env).await;
    assert!(!without.systems[0].clone_stubs);

    env.set_bool("ARCADE_CLONE_STUBS", true, system.id).await;
    let with = planned(&mut env).await;
    assert_eq!(with.systems[0].moves, []);
    assert!(with.systems[0].clone_stubs);
    assert!(apply(&mut env, &without.fingerprint).await.is_err());
    assert!(!stub.exists());
    apply(&mut env, &with.fingerprint).await.unwrap();
    assert!(stub.is_file());

    // those there are to go once it is off
    env.set_bool("ARCADE_CLONE_STUBS", false, system.id).await;
    let plan = planned(&mut env).await;
    assert!(plan.systems[0].clone_stubs);
    apply(&mut env, &plan.fingerprint).await.unwrap();
    assert!(!stub.exists());
    assert!(!planned(&mut env).await.systems[0].clone_stubs);
}

/// A file that is another game's and already in that one's place moves nothing, but its
/// old game loses it: the review counts that, and applies it.
#[tokio::test]
async fn test_replaced_file_in_its_place() {
    let mut env = TestEnv::new().await;
    let games: [GameRoms; 2] = [
        ("Alpha", &[("1.bin", b"alpha")]),
        ("Beta", &[("1.bin", b"beta")]),
    ];
    let directory = flat_library(&mut env, &games).await;
    let system = env.system().await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    let place = directory.join("Beta").join("1.bin");
    std::fs::create_dir(directory.join("Beta")).unwrap();
    std::fs::rename(directory.join("1.bin"), &place).unwrap();
    let romfile = find_romfiles_owned_by_system_id(&mut env.connection, system.id)
        .await
        .remove(0);
    let path = Path::new("Test System").join("Beta").join("1.bin");
    update_romfile(
        &mut env.connection,
        romfile.id,
        path.to_str().unwrap(),
        4,
        Some(system.id),
    )
    .await
    .unwrap();

    let plan = planned(&mut env).await;

    assert_eq!(plan.systems[0].moves, []);
    assert_eq!(plan.systems[0].changed_games, 1);
    apply(&mut env, &plan.fingerprint).await.unwrap();
    assert!(place.is_file());
    let left = planned(&mut env).await;
    assert_eq!(left.systems[0].changed_games, 0);
    assert_ne!(left.fingerprint, plan.fingerprint);
}
