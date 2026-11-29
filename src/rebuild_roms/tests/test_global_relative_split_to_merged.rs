use super::merged_set::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a split set in the system's directory beneath the global one, its
    // rows stored relative to the global directory
    let mut env = TestEnv::new().await;
    import_split_set_beneath(&mut env, "MAME").await;
    for romfile in env.romfiles().await {
        env.store_relative_to_global(romfile, "MAME").await;
    }

    // when
    let system = rebuild(&mut env.connection, &env.progress_bar, "MERGED").await;

    // then the parent's ZIP keeps its own files and gains its clones', under
    // its one row
    assert_merged(&mut env.connection, &system).await;
    assert_checks(&mut env.connection, &env.progress_bar).await;
}
