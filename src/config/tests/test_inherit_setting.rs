use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a system with an empty list where the global one has a region
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let TestEnv {
        connection,
        progress_bar,
        ..
    } = &mut env;
    let key = "REGIONS_ONE";
    for system_id in [None, Some(system.id)] {
        add_to_list(connection, progress_bar, key, "US", system_id)
            .await
            .unwrap();
    }
    remove_from_list(connection, progress_bar, key, "US", Some(system.id))
        .await
        .unwrap();
    assert!(get_list(connection, key, Some(system.id)).await.is_empty());

    // when it is to follow the global one again
    let matches = subcommand()
        .try_get_matches_from(["config", "--system", &system.name, "--inherit", key])
        .unwrap();
    main(connection, &matches, progress_bar).await.unwrap();

    // then it does, twice over changing nothing
    assert_eq!(get_list(connection, key, Some(system.id)).await, ["US"]);
    main(connection, &matches, progress_bar).await.unwrap();

    // and the global settings, or one that doesn't exist, can't
    assert!(inherit_setting(connection, key, None).await.is_err());
    let unknown = inherit_setting(connection, "UNKNOWN", Some(system.id)).await;
    assert!(unknown.is_err());
    let alone = subcommand().try_get_matches_from(["config", "--inherit", key]);
    assert!(alone.is_err());
}
