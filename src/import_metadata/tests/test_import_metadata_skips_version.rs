use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given an imported annotation file
    let mut env = TestEnv::with_dat("Language Test System (20200721).dat").await;
    let system = env.system().await;

    let path = env.tmp_directory.join("Language Test System.json");
    std::fs::write(
        &path,
        r#"{
            "version": "2026-12-07",
            "releases": [
                { "name": "Language Game (USA)", "sha1": ["718854296187f4cfd4c932ed62786dba5f40da2f"], "languages": ["En"] }
            ]
        }"#,
    )
    .unwrap();
    env.run(&["import-metadata", path.to_str().unwrap()])
        .await
        .unwrap();

    // and a new file of the same version naming another release
    std::fs::write(
        &path,
        r#"{
            "version": "2026-12-07",
            "releases": [
                { "name": "Language Game (Europe) (En,Fr)", "sha1": ["03f4d640ffc8fc9adc9ff0474d1c0caaafc2852d"], "languages": ["En", "Fr"] }
            ]
        }"#,
    )
    .unwrap();

    // when it's imported again
    let imported = import_annotations(&mut env.connection, &env.progress_bar, &path, false)
        .await
        .unwrap();

    // then it's skipped and the stored releases are left alone
    assert_eq!(imported, None);
    let releases = find_annotation_releases_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(
        releases
            .iter()
            .map(|release| release.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Language Game (USA)"]
    );

    // when it's forced
    env.run(&["import-metadata", "-f", path.to_str().unwrap()])
        .await
        .unwrap();

    // then it replaces the previous annotations
    let releases = find_annotation_releases_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(
        releases
            .iter()
            .map(|release| release.name.as_str())
            .collect::<Vec<_>>(),
        vec!["Language Game (Europe) (En,Fr)"]
    );
}
