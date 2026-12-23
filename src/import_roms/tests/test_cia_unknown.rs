use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a CIA no imported DAT lists
    let mut env = TestEnv::with_dat("Test System (20261025) (CDN).dat").await;
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    let system = env.system().await;

    // when
    import_cia(
        &mut env.connection,
        &env.progress_bar,
        &Some(&system),
        &HashSet::new(),
        CommonRomfile::from_path(&cia).unwrap(),
        false,
        false,
        UnattendedMode::Skip,
        false,
    )
    .await
    .unwrap();

    // then, neither trashed nor deleted, it is left where it is
    assert!(cia.is_file());
    assert!(find_romfiles(&mut env.connection).await.is_empty());
}
