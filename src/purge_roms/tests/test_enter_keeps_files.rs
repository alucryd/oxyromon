use super::*;
use crate::test_support::TestEnv;

/// `--orphan` and `--foreign` delete files, an orphan outside the Trash and a
/// text file oxyromon never saw among them, so Enter at their prompts keeps
/// them and `--yes` is needed to delete them.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let system = env.system().await;
    delete_game_by_name_and_system_id(&mut env.connection, "Test Game (USA, Europe)", system.id)
        .await;
    let orphan = find_romfiles(&mut env.connection).await.remove(0);
    let orphan_path = env.rom_directory.join(&orphan.path);
    let notes_path = env.rom_directory.join("notes.txt");
    std::fs::write(&notes_path, "my notes").unwrap();

    // when pressing Enter
    env.run(&["purge-roms", "--orphan", "--foreign"])
        .await
        .unwrap();

    // then
    assert!(orphan_path.is_file());
    assert!(notes_path.is_file());
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 1);

    // when
    env.run(&["purge-roms", "--orphan", "--yes"]).await.unwrap();

    // then
    assert!(!orphan_path.exists());
    assert!(notes_path.is_file());
    assert!(find_romfiles(&mut env.connection).await.is_empty());

    // when
    env.run(&["purge-roms", "--foreign", "--yes"])
        .await
        .unwrap();

    // then
    assert!(!notes_path.exists());
}
