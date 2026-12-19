use super::*;
use crate::test_support::TestEnv;
use tokio::fs;

async fn import(env: &mut TestEnv, fixture: &str, name: &str, patch_type: &PatchType) {
    let path = env.tmp_directory.join(name);
    fs::copy(env.fixture_source(fixture), &path).await.unwrap();
    import_patch(
        &mut env.connection,
        &env.progress_bar,
        &path,
        patch_type,
        false,
        false,
        None,
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn reimporting_rebuilds_only_the_missing_delta() {
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let rom = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&rom]).await;
    let bps = "Test Game (USA, Europe) (BPS).bps";
    import(
        &mut env,
        "Test Game (USA, Europe).bps",
        bps,
        &PatchType::Bps,
    )
    .await;
    let ips = "Test Game (USA, Europe) (IPS).ips";
    import(
        &mut env,
        "Test Game (USA, Europe).ips",
        ips,
        &PatchType::Ips,
    )
    .await;
    let system = env.system().await;
    let directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let first = directory.join("Test Game (USA, Europe).flux");
    let second = directory.join("Test Game (USA, Europe).flux1");
    let built = fs::read(&second).await.unwrap();

    // a stored delta is not written again, so this mark survives
    fs::write(&first, b"kept").await.unwrap();
    fs::remove_file(&second).await.unwrap();
    // the IPS's delta is the one missing, so importing it again retries
    import(
        &mut env,
        "Test Game (USA, Europe).ips",
        ips,
        &PatchType::Ips,
    )
    .await;

    assert_eq!(fs::read(&first).await.unwrap(), b"kept");
    assert_eq!(fs::read(&second).await.unwrap(), built);
}
