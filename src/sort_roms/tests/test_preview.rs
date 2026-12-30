use super::*;
use plan::{Destination::*, SortExample};

const ONE: &str = "Title (USA)";
const TWO: &str = "Title (Europe)";
const THREE: &str = "Title (Japan)";

/// The preview with these `REGIONS_ONE` and `REGIONS_ALL` proposed.
async fn preview_with(env: &mut TestEnv, one: &[&str], all: &[&str]) -> SortPreview {
    let list = |regions: &[&str]| regions.iter().map(|region| region.to_string()).collect();
    let proposed = SortRegions {
        one: list(one),
        all: list(all),
    };
    preview(&mut env.connection, None, None, Some(proposed))
        .await
        .unwrap()
}

/// Each release's destination and reason.
fn filed(example: &SortExample) -> BTreeMap<&str, (Destination, &str)> {
    let releases = example.releases.iter();
    releases
        .map(|release| {
            (
                release.name.as_str(),
                (release.destination, release.why.as_str()),
            )
        })
        .collect()
}

async fn infer_clones(env: &mut TestEnv) {
    set_bool(&mut env.connection, "INFER_CLONES", true, None).await;
}

#[tokio::test]
async fn test_preferred_copy() {
    // given both a US and a European release
    let (mut env, _) = library(&[(ONE, "a", "a.rom"), (TWO, "b", "b.rom")]).await;
    infer_clones(&mut env).await;
    let before = places(&mut env).await;

    // when US then Europe are preferred, and nothing else is kept
    let preview = preview_with(&mut env, &["US", "EU"], &[]).await;

    // then Europe goes to Trash, and to the system folder when kept
    let example = preview.example.unwrap();
    assert_eq!(filed(&example)[ONE].0, OneRegion);
    assert_eq!(filed(&example)[TWO].0, Trash);
    assert!(filed(&example)[TWO].1.contains(ONE));
    let example = preview_with(&mut env, &["US", "EU"], &["ZZ"])
        .await
        .example
        .unwrap();
    assert_eq!(filed(&example)[TWO].0, System);

    // and stays kept when nothing is picked any more
    let example = preview_with(&mut env, &[], &["ZZ"]).await.example.unwrap();
    assert_eq!(filed(&example)[TWO].0, System);

    // and neither the settings nor the files changed
    assert!(
        get_list(&mut env.connection, "REGIONS_ONE", None)
            .await
            .is_empty()
    );
    assert_eq!(places(&mut env).await, before);
}

#[tokio::test]
async fn test_missing_preferred_copy() {
    // given a European release, the US one being missing
    let (mut env, _) = library(&[(ONE, "a", "a.rom"), (TWO, "b", "b.rom")]).await;
    infer_clones(&mut env).await;
    let system = env.system().await;
    for romfile in find_romfiles_by_system_id(&mut env.connection, system.id).await {
        if romfile.path.ends_with("a.rom") {
            delete_romfile_by_id(&mut env.connection, romfile.id).await;
        }
    }
    compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();

    // when US then Europe are preferred
    let example = preview_with(&mut env, &["US", "EU"], &[])
        .await
        .example
        .unwrap();

    // then Europe stands in for it, and says so
    let (destination, why) = filed(&example)[TWO];
    assert_eq!(destination, OneRegion);
    assert!(why.contains("ranks higher, but you don't have it"), "{why}");
    let usa = example.releases.iter().find(|release| release.name == ONE);
    assert!(!usa.unwrap().owned);
}

#[tokio::test]
async fn test_ungrouped() {
    // given a DAT that groups nothing, and titles not inferred
    let (mut env, _) = library(&[
        (ONE, "a", "a.rom"),
        (TWO, "b", "b.rom"),
        (THREE, "c", "c.rom"),
    ])
    .await;

    // when one of each is asked for
    let preview = preview_with(&mut env, &["US", "EU"], &[]).await;

    // then the example shows several going to 1G1R, and the system is named
    let example = preview.example.unwrap();
    let to_one_region = filed(&example)
        .values()
        .filter(|(destination, _)| *destination == OneRegion)
        .count();
    assert_eq!((example.releases.len(), to_one_region), (3, 2));
    assert_eq!(preview.ungrouped, ["Test System"]);

    // but not when titles are inferred, or none is picked
    assert!(preview_with(&mut env, &[], &[]).await.ungrouped.is_empty());
    infer_clones(&mut env).await;
    let grouped = preview_with(&mut env, &["US"], &[]).await;
    assert!(grouped.ungrouped.is_empty());
}

#[tokio::test]
async fn test_same_title_and_own_regions() {
    // given two titles, the second with fewer releases
    let (mut env, _) = library(&[
        (ONE, "a", "a.rom"),
        (TWO, "b", "b.rom"),
        ("Other (USA)", "c", "c.rom"),
    ])
    .await;
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let other = games.iter().find(|game| game.name == "Other (USA)");

    // when the second is asked for
    let id = other.map(|game| game.id);
    let asked = preview(&mut env.connection, Some(&system), id, None)
        .await
        .unwrap();

    // then it is the one shown
    assert_eq!(asked.example.unwrap().releases[0].name, "Other (USA)");

    // and a system with regions of its own is no example of the global ones
    add_to_list(
        &mut env.connection,
        &env.progress_bar,
        "REGIONS_ALL",
        "US",
        Some(system.id),
    )
    .await
    .unwrap();
    let global = preview(&mut env.connection, None, None, None)
        .await
        .unwrap();
    assert!(global.example.is_none());
}
