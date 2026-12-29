use super::*;
use crate::test_support::TestEnv;

/// A PlayStation 3 folder names no system: unattended, it is skipped with a
/// warning rather than left waiting for an answer.
#[tokio::test]
async fn test_ps3_folder_without_system() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let folder = env.tmp_directory.join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join(PS3_DISC_SFB), "").unwrap();

    // when
    let output = import_with_output(&mut env, &["-u", "skip"], &folder).await;

    // then
    assert!(
        output.contains("PlayStation 3 folder needs a system, skipping"),
        "{output}"
    );
    assert!(env.romfiles().await.is_empty());
}
