use super::*;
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
        "no file moved, 1 left where they are as another file has their place"
    );
}
