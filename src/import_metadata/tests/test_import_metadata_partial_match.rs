use super::*;
use crate::test_support::TestEnv;

/// The SHA1 of `Language Game (USA).rom`, as the DAT gives it
const USA_SHA1: &str = "718854296187f4cfd4c932ed62786dba5f40da2f";
/// The SHA1 of `Language Game (Europe) (En,Fr).rom`, as the DAT gives it
const EUROPE_SHA1: &str = "03f4d640ffc8fc9adc9ff0474d1c0caaafc2852d";

#[tokio::test]
async fn test() {
    // given a release holding the USA game's ROM and one the DAT doesn't
    // have, as a disc sharing a track with another region's would, and a
    // release holding only the European game's ROM
    let mut env = TestEnv::with_dat("Language Test System (20200721).dat").await;
    let system = env.system().await;
    let path = env.tmp_directory.join("Language Test System.json");
    std::fs::write(
        &path,
        format!(
            r#"{{
                "version": "2026-12-08",
                "releases": [
                    {{ "name": "Shared Track Game", "sha1": ["{USA_SHA1}", "{}"], "languages": ["De"] }},
                    {{ "name": "Language Game (Europe) (En,Fr)", "sha1": ["{EUROPE_SHA1}"], "languages": ["En"] }}
                ]
            }}"#,
            "0".repeat(40)
        ),
    )
    .unwrap();

    // when
    env.run(&["import-metadata", path.to_str().unwrap()])
        .await
        .unwrap();

    // then only the game holding all of a release's SHA1s gets its languages
    let languages = find_annotated_languages_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(languages.len(), 1);
    assert_eq!(languages.into_values().next(), Some(vec!["En".to_string()]));
}
