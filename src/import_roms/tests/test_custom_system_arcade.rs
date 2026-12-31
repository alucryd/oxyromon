use super::custom_system::*;
use super::*;

/// A DAT of machines makes the system an arcade one, which adds no games.
#[tokio::test]
async fn test() {
    let mut env = custom_library().await;
    env.import_dat_replacing(
        "Test System (20200721) (MAME).dat",
        &[("Test System (MAME)", "System")],
    )
    .await;
    let system = env.system().await;
    assert!(system.arcade);
    assert!(!get_bool(&mut env.connection, CUSTOM_SYSTEM, Some(system.id)).await);

    let path = write(&env, NEW);
    let summary = import_with(&mut env, &["-s", "System"], &path).await;

    assert!(summary.games.is_empty());
    assert!(path.exists());
}
