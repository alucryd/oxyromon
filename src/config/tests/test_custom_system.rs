use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;

    // marked and unmarked, one system at a time
    let set = |value| ["config", "-n", "Test System", "-s", CUSTOM_SYSTEM, value];
    for value in [true, false] {
        env.run(&set(if value { "true" } else { "false" }))
            .await
            .unwrap();
        assert_eq!(
            get_bool(&mut env.connection, CUSTOM_SYSTEM, Some(system.id)).await,
            value
        );
    }
    assert!(
        env.run(&["config", "-s", CUSTOM_SYSTEM, "true"])
            .await
            .is_err()
    );
    assert!(!get_bool(&mut env.connection, CUSTOM_SYSTEM, None).await);
}

#[tokio::test]
async fn test_arcade() {
    let mut env = TestEnv::new().await;
    let dat = env.fixture("Test System (20200721) (MAME).dat").await;
    env.run(&["import-dats", "--arcade", dat.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    assert!(system.arcade);
    let result = set_setting(
        &mut env.connection,
        &env.progress_bar,
        CUSTOM_SYSTEM,
        "true",
        Some(system.id),
    )
    .await;
    assert!(result.is_err());
}
