use super::*;
use crate::test_support::{DAT, TestEnv};

/// A region the settings or the command line cannot hold is an error naming
/// it, not a panic.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat(DAT).await;

    // when, then
    let error = env
        .run(&["sort-roms", "--all", "-y", "--regions", "US,EU"])
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("US,EU"), "{error:#}");

    // when an earlier version let it into the settings, then
    set_string(&mut env.connection, "REGIONS_ALL", "US,EU", None).await;
    let error = env.run(&["sort-roms", "--all", "-y"]).await.unwrap_err();
    assert!(format!("{error:#}").contains("REGIONS_ALL"), "{error:#}");
    env.run(&["config", "--remove", "REGIONS_ALL", "US,EU"])
        .await
        .unwrap();
    env.run(&["sort-roms", "--all", "-y"]).await.unwrap();
}
