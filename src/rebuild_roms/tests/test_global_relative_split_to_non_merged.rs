use super::merged_set::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a split set in the system's directory beneath the global one, its
    // rows stored relative to the global directory
    let mut env = TestEnv::new().await;
    let (system, _) = import_split_set_beneath(&mut env, "MAME").await;
    let system_directory = env.system_directory(&system).await;
    for romfile in env.romfiles().await {
        env.store_relative_to_global(romfile, "MAME").await;
    }

    // when
    let system = rebuild(&mut env.connection, &env.progress_bar, "NON_MERGED").await;

    // then each clone's ZIP gains its parent's files, none left loose beside it
    assert_eq!(system.merging, Merging::NonMerged as i64);
    assert_eq!(
        entry_names(&system_directory.join("Test Clone 1.zip")),
        ["Test Clones.rom", "Test Common.rom", "Test Program.rom"]
    );
    assert_eq!(
        entry_names(&system_directory.join("Test Clone 2.zip")),
        ["Test Clones.rom", "Test Common.rom"]
    );
    assert!(!system_directory.join("Test Clone 1").exists());
    assert!(!system_directory.join("Test Clone 2").exists());
    assert_eq!(env.romfiles().await.len(), 3);
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
    }
    assert_checks(&mut env.connection, &env.progress_bar).await;
}
