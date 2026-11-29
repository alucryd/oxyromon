use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: the system's ROM_DIRECTORY set explicitly to the global one
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let rom_directory = env.rom_directory.clone();
    env.set_system_rom_directory(&system, &rom_directory).await;
    let romfile_path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&romfile_path]).await;

    // when
    env.run(&["sort-roms", "-a", "-y", "-o", "US"])
        .await
        .unwrap();

    // then: as a system with no directory of its own
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.path, "Test System/1G1R/Test Game (USA, Europe).rom");
    assert_eq!(
        romfile.as_common(&mut env.connection).await.unwrap().path,
        env.rom_directory.join(&romfile.path)
    );
    assert!(env.rom_directory.join(&romfile.path).is_file());
}
