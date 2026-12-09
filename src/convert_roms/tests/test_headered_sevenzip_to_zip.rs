use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20210402) (Headered).dat").await;

    let romfile_path = env
        .fixture("Test Game (USA, Europe) (Headered).rom.7z")
        .await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    // a ROM behind a header only matches its system's DAT
    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        romfile_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // when
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();

    // then
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);

    let rom = roms.first().unwrap();
    let romfile = romfiles.first().unwrap();
    assert_eq!(
        romfile.path,
        env.stored_path(&system_directory.join("Test Game (USA, Europe).zip")),
    );
    assert!(env.rom_directory.join(&romfile.path).is_file());
    assert_eq!(rom.romfile_id, Some(romfile.id));
    assert!(
        !system_directory
            .join("Test Game (USA, Europe).7z")
            .is_file()
    );

    // the header is kept, only left out of the check
    let archive_romfiles = romfile
        .as_common(&mut env.connection)
        .await
        .unwrap()
        .as_archive(&env.progress_bar, None)
        .await
        .unwrap();
    assert_eq!(archive_romfiles.len(), 1);
    assert_eq!(archive_romfiles[0].size, 272);
}
