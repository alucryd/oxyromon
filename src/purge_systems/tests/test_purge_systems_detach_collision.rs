use super::*;
use crate::test_support::TestEnv;
use std::path::Path;

#[tokio::test]
async fn test() {
    // given a system's ROM_DIRECTORY inside the global one, and a row already
    // holding the path its romfile would be detached to
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let system_rom_directory = env.rom_directory.join("NoIntro");
    env.set_system_rom_directory(&system, &system_rom_directory)
        .await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;
    let romfile = env.single_romfile().await;
    let name = Path::new(&romfile.path)
        .file_name()
        .unwrap()
        .to_str()
        .unwrap();
    let taken = format!("NoIntro/Test System/Trash/{name}");
    create_romfile(&mut env.connection, &taken, 1, RomfileType::Romfile, None)
        .await
        .unwrap();

    // when
    let result = purge_system(&mut env.connection, &env.progress_bar, &system).await;

    // then it fails, rather than panicking, and nothing is detached or deleted
    assert!(result.is_err());
    assert!(
        find_systems(&mut env.connection)
            .await
            .iter()
            .any(|found| found.id == system.id)
    );
    assert_eq!(env.romfiles_of(&system).await.len(), 1);
}
