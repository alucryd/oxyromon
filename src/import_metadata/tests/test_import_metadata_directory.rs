use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two systems and a directory holding one annotation file for
    // each, and a file the import shouldn't look at
    let mut env = TestEnv::new().await;
    env.import_dats(&[
        "Language Test System (20200721).dat",
        "Test System (20261111) (Clone Lists).dat",
    ])
    .await;

    let directory = env.tmp_directory.join("annotations");
    std::fs::create_dir(&directory).unwrap();
    std::fs::write(
        directory.join("Language Test System.json"),
        r#"{
            "version": "2026-12-07",
            "releases": [
                { "name": "Language Game (USA)", "sha1": ["718854296187f4cfd4c932ed62786dba5f40da2f"], "languages": ["En", "Fr"] }
            ]
        }"#,
    )
    .unwrap();
    std::fs::write(
        directory.join("Test System (Clone Lists) (Redump).json"),
        r#"{
            "version": "2026-12-08",
            "releases": []
        }"#,
    )
    .unwrap();
    std::fs::write(directory.join("notes.txt"), "not metadata").unwrap();

    // when the directory is imported
    env.run(&["import-metadata", directory.to_str().unwrap()])
        .await
        .unwrap();

    // then both files were read and the text file left alone
    let language_system = find_system_by_name(&mut env.connection, "Language Test System").await;
    assert_eq!(
        find_annotation_version_by_system_id(&mut env.connection, language_system.unwrap().id)
            .await
            .as_deref(),
        Some("2026-12-07")
    );
    let clone_lists_system =
        find_system_by_name(&mut env.connection, "Test System (Clone Lists)").await;
    assert_eq!(
        find_annotation_version_by_system_id(&mut env.connection, clone_lists_system.unwrap().id)
            .await
            .as_deref(),
        Some("2026-12-08")
    );
}
