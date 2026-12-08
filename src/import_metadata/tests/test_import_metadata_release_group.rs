use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    // a Redump DAT
    env.import_dats(&["Test System (20261111) (Clone Lists).dat"])
        .await;

    let system = env.system().await;

    // and a No-Intro annotation file for a system of the same name
    let path = env
        .tmp_directory
        .join("Test System (Clone Lists) (No-Intro).json");
    std::fs::write(
        &path,
        r#"{
            "version": "2026-12-07",
            "system": "Test System (Clone Lists)",
            "group": "No-Intro",
            "releases": []
        }"#,
    )
    .unwrap();

    // when
    let imported = import_annotations(&mut env.connection, &env.progress_bar, &path, false)
        .await
        .unwrap();

    // then
    assert_eq!(imported, None);
    assert!(
        find_annotation_version_by_system_id(&mut env.connection, system.id)
            .await
            .is_none()
    );
}
