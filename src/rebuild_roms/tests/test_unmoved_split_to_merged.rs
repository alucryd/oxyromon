use super::merged_set::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a split set whose system has a directory beneath the global one,
    // its files still in the global directory
    let mut env = TestEnv::new().await;
    let (system, system_rom_directory) = import_split_set_beneath(&mut env, "MAME").await;
    let system_directory = env.system_directory(&system).await;
    let global_system_directory = env.rom_directory.join(
        system_directory
            .strip_prefix(&system_rom_directory)
            .unwrap(),
    );
    for romfile in env.romfiles().await {
        env.move_to_global_directory(&romfile, &system_rom_directory)
            .await;
    }

    // when
    let system = rebuild(&mut env.connection, &env.progress_bar, "MERGED").await;

    // then the clones merge into the parent's ZIP where it is, and none is
    // written in the system's directory to shadow it
    assert_merged_in(&mut env.connection, &system, &global_system_directory).await;
    assert!(!system_directory.join("Test Parent.zip").exists());
    let romfile = env.single_romfile().await;
    assert_eq!(
        resolve_romfile_path(&mut env.connection, romfile.system_id, &romfile.path).await,
        global_system_directory.join("Test Parent.zip")
    );
    assert_checks(&mut env.connection, &env.progress_bar).await;
}
