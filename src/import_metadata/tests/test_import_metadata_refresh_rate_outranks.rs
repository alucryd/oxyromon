use super::*;
use crate::test_support::TestEnv;

/// The SHA1 of `Rate Game (Spain) (Es).rom`, the game's first ROM, annotated
/// at 50 Hz: a verified stub from `tests/`, reused by the DAT so the two-ROM
/// game carries real checksums
const DISK_ONE_SHA1: &str = "0143cbdfed58cd6925b14f28bd8cefed18768b7b";
/// The SHA1 of `Rate Game (Spain) (Rev 1) (Es).rom`, the game's second ROM,
/// annotated as selectable
const DISK_TWO_SHA1: &str = "f8b64845ad33084d948452de2207fe795ce4e919";

#[tokio::test]
async fn test() {
    // given a two-ROM game and two releases of one SHA1 each, a plain 50 and
    // a selectable 50/60, both of which the game matches
    let mut env = TestEnv::with_dat("Dual Rate Test System (20261209).dat").await;
    let system = env.system().await;
    let path = env.tmp_directory.join("Dual Rate Test System.json");
    std::fs::write(
        &path,
        format!(
            r#"{{
                "version": "2026-12-09",
                "system": "Dual Rate Test System",
                "video_standard": true,
                "releases": [
                    {{ "name": "Dual Rate Game (Europe) (En)", "sha1": ["{DISK_ONE_SHA1}"], "refresh_rate": "50" }},
                    {{ "name": "Dual Rate Game (Europe) (En) (Selected)", "sha1": ["{DISK_TWO_SHA1}"], "refresh_rate": "50/60" }}
                ]
            }}"#
        ),
    )
    .unwrap();

    // when
    env.run(&["import-metadata", path.to_str().unwrap()])
        .await
        .unwrap();

    // then the game keeps one rate, and the selectable annotation outranks
    // the plain 50 whichever of the two matching releases the query returns
    // first
    let rates = find_annotated_refresh_rates_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(rates.len(), 1);
    assert_eq!(rates.values().next(), Some(&"50/60".to_string()));
}
