use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    let patch_path = env.fixture("Test Game (USA, Europe).ips").await;
    let system = env.system().await;
    env.import_roms(&[&romfile_path]).await;

    // when
    import_patch(
        &mut env.connection,
        &env.progress_bar,
        &patch_path,
        &PatchType::Ips,
        false,
        false,
        None,
    )
    .await
    .unwrap();

    // then
    let romfiles = env.romfiles().await;
    let patch = romfiles
        .iter()
        .find(|romfile| romfile.path.ends_with(".ips"))
        .unwrap();
    assert_eq!(patch.system_id, Some(system.id));
}
