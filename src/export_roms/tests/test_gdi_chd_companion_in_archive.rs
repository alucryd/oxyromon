use super::*;
use crate::test_support::snapshot;

#[tokio::test]
async fn test() {
    // given two GDI games in CHDs, the IP.BIN of the first in a ZIP
    let (mut env, folder) = TestEnv::with_gdi_companion_in_archive("ZIP").await;
    env.run(&["config", "--unset", "PREFER_FORMAT"])
        .await
        .unwrap();
    env.import_roms(&[&folder]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let before = snapshot(&system_directory);

    // when, then the first game is skipped and the second exported
    assert_only_exported(
        &mut env,
        "ZIP",
        "Companion ROM \"IP.BIN\" is in an archive",
        "Good Game (USA).zip",
    )
    .await;
    assert_eq!(snapshot(&system_directory), before);
}
