use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let path = env.tmp_directory.join("Unknown System (Redump).json");
    std::fs::write(
        &path,
        r#"{
            "version": "2026-12-07",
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
}
