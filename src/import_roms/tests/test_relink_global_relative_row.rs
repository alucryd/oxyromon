use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a row stored relative to the global directory, its file in the
    // system's directory beneath it
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let legacy = env.legacy_rows("NoIntro").await;
    let system = env.system().await;
    let path = env.rom_directory.join(&legacy.global_relative.path);

    // when
    create_or_update_romfile(
        &mut env.connection,
        &env.progress_bar,
        &path,
        &[],
        Some(system.id),
    )
    .await
    .unwrap();

    // then that row is updated, now relative to the system's directory, and
    // no other created
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 3);
    let romfile = romfiles
        .iter()
        .find(|romfile| romfile.id == legacy.global_relative.id)
        .unwrap();
    assert_eq!(legacy.system_rom_directory.join(&romfile.path), path);
}
