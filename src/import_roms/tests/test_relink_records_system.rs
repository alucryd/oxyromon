use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let system = env.system().await;
    let before = env.single_romfile().await;
    sqlx::query("UPDATE romfiles SET system_id = NULL")
        .execute(&mut *env.connection)
        .await
        .unwrap();

    // when
    let path = env.romfile_path(&before);
    create_or_update_romfile(
        &mut env.connection,
        &env.progress_bar,
        &path,
        &[],
        Some(system.id),
    )
    .await
    .unwrap();

    // then
    let after = env.single_romfile().await;
    assert_eq!(after.system_id, Some(system.id));
    assert_eq!(after.path, before.path);
}
