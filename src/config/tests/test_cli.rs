use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;

    // SET a boolean
    env.run(&["config", "--set", "PREFER_PARENTS", "true"])
        .await
        .unwrap();
    assert!(get_bool(&mut env.connection, "PREFER_PARENTS", None).await);

    // SET a valid choice
    env.run(&["config", "--set", "PREFER_REGIONS", "broad"])
        .await
        .unwrap();
    assert_eq!(
        get_string(&mut env.connection, "PREFER_REGIONS", None)
            .await
            .as_deref(),
        Some("broad")
    );

    // SET an invalid choice is rejected, leaving the previous value untouched
    env.run(&["config", "--set", "PREFER_REGIONS", "bogus"])
        .await
        .unwrap_err();
    assert_eq!(
        get_string(&mut env.connection, "PREFER_REGIONS", None)
            .await
            .as_deref(),
        Some("broad")
    );

    // SET a list directly is rejected
    env.run(&["config", "--set", "REGIONS_ALL", "US"])
        .await
        .unwrap_err();
    assert!(
        !get_list(&mut env.connection, "REGIONS_ALL", None)
            .await
            .contains(&"US".to_string())
    );

    // ADD then read back
    env.run(&["config", "--add", "REGIONS_ALL", "US"])
        .await
        .unwrap();
    assert!(
        get_list(&mut env.connection, "REGIONS_ALL", None)
            .await
            .contains(&"US".to_string())
    );

    // ADD an invalid value to a choice-list is rejected
    env.run(&["config", "--add", "REGIONS_ONE_ARCADE", "bogus"])
        .await
        .unwrap_err();
    assert!(
        !get_list(&mut env.connection, "REGIONS_ONE_ARCADE", None)
            .await
            .contains(&"bogus".to_string())
    );

    // ADD anything but a region code to a list of regions is rejected
    for value in ["US,EU,JP", "US|EU", "Europe", ""] {
        let error = env
            .run(&["config", "--add", "REGIONS_ALL", value])
            .await
            .unwrap_err();
        assert!(error.to_string().contains("region code"), "{error}");
    }
    assert_eq!(
        get_list(&mut env.connection, "REGIONS_ALL", None).await,
        ["US"]
    );

    // a system no name matches is an error
    env.run(&["config", "-n", "Unknown", "--add", "REGIONS_ALL", "EU"])
        .await
        .unwrap_err();

    // REMOVE
    env.run(&["config", "--remove", "REGIONS_ALL", "US"])
        .await
        .unwrap();
    assert!(
        !get_list(&mut env.connection, "REGIONS_ALL", None)
            .await
            .contains(&"US".to_string())
    );

    // UNSET a nullable list
    env.run(&["config", "--add", "REGIONS_ALL", "EU"])
        .await
        .unwrap();
    env.run(&["config", "--unset", "REGIONS_ALL"])
        .await
        .unwrap();
    assert!(
        get_list(&mut env.connection, "REGIONS_ALL", None)
            .await
            .is_empty()
    );

    // UNSET a non-nullable setting is rejected, value preserved
    env.run(&["config", "--unset", "PREFER_PARENTS"])
        .await
        .unwrap_err();
    assert!(get_bool(&mut env.connection, "PREFER_PARENTS", None).await);

    // GET and LIST just run without error
    env.run(&["config", "--get", "PREFER_PARENTS"])
        .await
        .unwrap();
    env.run(&["config", "--list"]).await.unwrap();

    // SET an unknown key is an error
    env.run(&["config", "--set", "NOT_A_SETTING", "x"])
        .await
        .unwrap_err();
}
