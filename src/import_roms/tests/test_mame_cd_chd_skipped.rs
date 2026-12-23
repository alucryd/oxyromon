use super::*;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let fixture_source = env.fixture_source("Test Game (USA, Europe) (Multiple Tracks).chd");
    let sha1 = chd_sha1(&fixture_source).await;

    env.import_mame_disk_dat(
        "Test System (MAME CD CHD Shared)",
        &[
            ("game_a", None, &[("shared", &sha1)]),
            ("game_b", None, &[("shared", &sha1)]),
        ],
    )
    .await;

    let system = env.system().await;
    let chd_path = env.tmp_directory.join("other_name.chd");
    tokio::fs::copy(&fixture_source, &chd_path).await.unwrap();

    // when
    let result = import_chd(
        &mut env.connection,
        &env.progress_bar,
        &Some(&system),
        &HashSet::new(),
        CommonRomfile::from_path(&chd_path).unwrap(),
        true,
        false,
        UnattendedMode::Skip,
    )
    .await
    .unwrap();

    // then
    assert_eq!(result, None);
    assert!(chd_path.exists());
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 0);
}
