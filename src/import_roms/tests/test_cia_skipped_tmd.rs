use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a CIA whose content one system lists, and whose TMD two do
    let mut env = TestEnv::new().await;
    for (system_name, content_size) in [("System One", "1163264"), ("System Two", "1")] {
        env.import_dat_replacing(
            "Test System (20231024) (CIA).dat",
            &[
                ("Test System (CIA)", system_name),
                ("1163264", content_size),
            ],
        )
        .await;
    }
    let cia_path = env.fixture("Test Game (USA, Europe).cia").await;

    // when the content matches and the TMD is skipped
    let (system_ids, game_ids) = import_cia(
        &mut env.connection,
        &env.progress_bar,
        &None,
        &HashSet::new(),
        CommonRomfile::from_path(&cia_path).unwrap(),
        false,
        false,
        UnattendedMode::Skip,
        false,
    )
    .await
    .unwrap();

    // then no game counts as imported, which would convert what the library has of it
    assert!(env.romfiles().await.is_empty());
    assert!(system_ids.is_empty());
    assert!(game_ids.is_empty());
}
