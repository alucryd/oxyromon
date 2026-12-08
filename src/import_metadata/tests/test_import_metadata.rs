use super::*;
use crate::test_support::TestEnv;

/// The SHA1 of `Language Game (USA).rom`, as the DAT gives it
const USA_SHA1: &str = "718854296187f4cfd4c932ed62786dba5f40da2f";
/// The SHA1 of `Language Game (Europe) (En,Fr).rom`, as the DAT gives it
const EUROPE_SHA1: &str = "03f4d640ffc8fc9adc9ff0474d1c0caaafc2852d";

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Language Test System (20200721).dat").await;
    let system = env.system().await;

    // two annotated releases, the SHA1 of the first written upper-case, a
    // release without a SHA1 and a refresh rate that is none of the three,
    // which are skipped, and a language that needs cleaning
    let path = env.tmp_directory.join("Language Test System.json");
    std::fs::write(
        &path,
        format!(
            r#"{{
                "version": "2026-12-07",
                "system": "Language Test System",
                "video_standard": true,
                "releases": [
                    {{ "name": "Language Game (USA)", "sha1": ["{}"], "languages": ["En", "Fr"], "refresh_rate": "60", "source": "tested on hardware" }},
                    {{ "name": "Language Game (Europe) (En,Fr)", "sha1": ["{}"], "languages": ["EN"] }},
                    {{ "name": "Language Game (France) (Fr)", "languages": ["Fr"] }},
                    {{ "name": "Broken Game", "sha1": ["not-a-sha1"], "languages": ["En"] }},
                    {{ "name": "Rate Game", "sha1": ["{}"], "languages": ["En"], "refresh_rate": "100" }}
                ]
            }}"#,
            USA_SHA1.to_uppercase(),
            EUROPE_SHA1,
            "0".repeat(40)
        ),
    )
    .unwrap();

    // when
    env.run(&["import-metadata", path.to_str().unwrap()])
        .await
        .unwrap();

    // then the file's version is stored with the system's video standard
    assert_eq!(
        find_annotation_version_by_system_id(&mut env.connection, system.id)
            .await
            .as_deref(),
        Some("2026-12-07")
    );
    let video_standard =
        sqlx::query_scalar::<_, i64>("SELECT video_standard FROM annotations WHERE system_id = ?")
            .bind(system.id)
            .fetch_one(&mut *env.connection)
            .await
            .unwrap();
    assert_eq!(video_standard, 1);

    // then one lower-cased row per SHA1 is stored, the release without a
    // SHA1, the one whose SHA1 doesn't parse and the one whose refresh rate
    // is none of the three skipped, and `EN` cleaned to `En`
    let releases = find_annotation_releases_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(
        releases,
        vec![
            AnnotationRelease {
                sha1: USA_SHA1.to_string(),
                name: "Language Game (USA)".to_string(),
                languages: "En,Fr".to_string(),
                refresh_rate: Some("60".to_string()),
            },
            AnnotationRelease {
                sha1: EUROPE_SHA1.to_string(),
                name: "Language Game (Europe) (En,Fr)".to_string(),
                languages: "En".to_string(),
                refresh_rate: None,
            },
        ]
    );

    // when another file replaces the first
    let directory = env.tmp_directory.join("replacements");
    std::fs::create_dir(&directory).unwrap();
    let path = directory.join("Language Test System.json");
    std::fs::write(
        &path,
        r#"{
            "version": "2026-12-08",
            "releases": [
                { "name": "Language Game (France) (Fr)", "sha1": ["3fe9913a1323a00f96cb7bcc1985ca743f7ec8d7"], "languages": ["Fr"] }
            ]
        }"#,
    )
    .unwrap();
    env.run(&["import-metadata", path.to_str().unwrap()])
        .await
        .unwrap();

    // then it goes to the system its name gives, and replaces the
    // annotations rather than adding to them
    assert_eq!(
        find_annotation_version_by_system_id(&mut env.connection, system.id)
            .await
            .as_deref(),
        Some("2026-12-08")
    );
}
