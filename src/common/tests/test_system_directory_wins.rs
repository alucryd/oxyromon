use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: a file at the romfile's path in both the system's directory and
    // the global one
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.rom_directory.join("NoIntro");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    let global_path = env.rom_directory.join(&romfile.path);
    tokio::fs::create_dir_all(global_path.parent().unwrap())
        .await
        .unwrap();
    tokio::fs::write(&global_path, b"not the imported file")
        .await
        .unwrap();

    // when
    let common_romfile = romfile.as_common(&mut env.connection).await.unwrap();

    // then
    assert_eq!(
        common_romfile.path,
        system_rom_directory.join(&romfile.path)
    );
    assert_eq!(common_romfile.system_id, Some(system.id));
}
