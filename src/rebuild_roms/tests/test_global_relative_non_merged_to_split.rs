use super::merged_set::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a non-merged set in the system's directory beneath the global one,
    // its rows stored relative to the global directory
    let mut env = TestEnv::new().await;
    let (system, system_rom_directory) = import_split_set_beneath(&mut env, "MAME").await;
    let system_directory = env.system_directory(&system).await;
    rebuild(&mut env.connection, &env.progress_bar, "NON_MERGED").await;
    for romfile in env.romfiles().await {
        env.store_relative_to_global(romfile, "MAME").await;
    }

    // when
    let system = rebuild(&mut env.connection, &env.progress_bar, "SPLIT").await;

    // then each clone keeps its ZIP, with its own files and none of its
    // parent's, and every row its file
    assert_eq!(system.merging, Merging::Split as i64);
    assert_eq!(
        entry_names(&system_directory.join("Test Parent.zip")),
        ["Test Common.rom", "Test Program.rom"]
    );
    assert_eq!(
        entry_names(&system_directory.join("Test Clone 1.zip")),
        ["Test Clones.rom", "Test Program.rom"]
    );
    assert_eq!(
        entry_names(&system_directory.join("Test Clone 2.zip")),
        ["Test Clones.rom"]
    );
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 3);
    for romfile in romfiles {
        assert!(
            system_rom_directory.join(&romfile.path).is_file(),
            "{}",
            romfile.path
        );
    }
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        assert_eq!(game.completion, Completion::Full as i64, "{}", game.name);
    }
    assert_checks(&mut env.connection, &env.progress_bar).await;
}
