use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given an annotated system
    let mut env = TestEnv::with_dat("Language Test System (20200721).dat").await;
    let system = env.system().await;
    let annotation = env.fixture("Language Test System.json").await;
    env.run(&["import-metadata", annotation.to_str().unwrap()])
        .await
        .unwrap();
    let version = find_annotation_version_by_system_id(&mut env.connection, system.id).await;
    let releases = find_annotation_releases_by_system_id(&mut env.connection, system.id).await;

    // when a newer file has no releases list
    let path = env.tmp_directory.join("Language Test System.json");
    std::fs::write(&path, r#"{ "version": "9999-12-31" }"#).unwrap();
    let result = env.run(&["import-metadata", path.to_str().unwrap()]).await;

    // then the import fails and the stored annotations are kept
    assert!(result.is_err());
    assert_eq!(
        find_annotation_version_by_system_id(&mut env.connection, system.id).await,
        version
    );
    assert_eq!(
        find_annotation_releases_by_system_id(&mut env.connection, system.id).await,
        releases
    );
}
