use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a romfile stored relative to its system's directory, outside the
    // global one, and another file at the same relative path in the global
    // directory
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.sibling_directory("elsewhere");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let before = env.single_romfile().await;
    let other_path = env.romfile_path(&before);
    tokio::fs::create_dir_all(other_path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::copy(system_rom_directory.join(&before.path), &other_path)
        .await
        .unwrap();

    // when the other file is recorded
    let result = create_or_update_romfile(
        &mut env.connection,
        &env.progress_bar,
        &other_path,
        &[],
        None,
    )
    .await;

    // then it creates a distinct global row rather than relinking the row of
    // the file in the system's own directory
    assert!(result.is_ok());
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 2);
    let original = romfiles.iter().find(|r| r.id == before.id).unwrap();
    assert_eq!(original.path, before.path);
    assert_eq!(original.system_id, Some(system.id));
    let created = romfiles.iter().find(|r| r.id != before.id).unwrap();
    assert_eq!(created.path, before.path);
    assert_eq!(created.system_id, None);
}
