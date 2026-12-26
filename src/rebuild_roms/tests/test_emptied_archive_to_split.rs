use super::merged_set::*;
use crate::test_support::{TestEnv, write_zip};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let system = import_split_set(&mut env).await;
    rebuild(&mut env.connection, &env.progress_bar, "NON_MERGED").await;
    let path = env.system_directory(&system).await.join("Test Clone 1.zip");
    write_zip(&path, &[], zip::CompressionMethod::Stored);
    let rows = env.rows().await;

    // when
    let error = env
        .run(&["rebuild-roms", "--all", "-m", "SPLIT"])
        .await
        .unwrap_err();

    // then
    let error = format!("{error:#}");
    assert!(error.contains("Failed to find"), "{error}");
    assert!(error.contains("Test Clone 1.zip"), "{error}");
    assert_eq!(env.rows().await, rows);
    assert!(path.is_file());
}
