use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: a system-relative, a global-relative and an unmoved row, the system's ROM_DIRECTORY
    // inside the global one
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let rows = env.legacy_rows("NoIntro").await;
    let system_rom_directory = rows.system_rom_directory.clone();

    // then: each resolves to its file
    assert_eq!(
        rows.system_relative
            .as_common(&mut env.connection)
            .await
            .unwrap()
            .path,
        system_rom_directory.join("Test System/Test Game (USA, Europe) (ISO).iso")
    );
    assert_eq!(
        rows.global_relative
            .as_common(&mut env.connection)
            .await
            .unwrap()
            .path,
        system_rom_directory.join("Test System/Test Game (USA, Europe).rom")
    );
    assert_eq!(
        rows.unmoved
            .as_common(&mut env.connection)
            .await
            .unwrap()
            .path,
        env.rom_directory.join("Test System/Test Game (Japan).rom")
    );

    // when
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then: the unmoved file moves into the system's directory, and its row
    // becomes system-relative, the directory it left removed
    let unmoved = find_romfile_by_id(&mut env.connection, rows.unmoved.id).await;
    assert_eq!(unmoved.path, "Test System/Test Game (Japan).rom");
    assert!(
        system_rom_directory
            .join("Test System/Test Game (Japan).rom")
            .is_file()
    );
    assert!(!env.rom_directory.join("Test System").exists());

    // then: the global-relative file, already in place, and its row are left as they are
    let global_relative = find_romfile_by_id(&mut env.connection, rows.global_relative.id).await;
    assert!(global_relative.path.starts_with("NoIntro/"));
    assert!(env.rom_directory.join(&global_relative.path).is_file());

    // then: so is the system-relative row
    let system_relative = find_romfile_by_id(&mut env.connection, rows.system_relative.id).await;
    assert_eq!(system_relative.path, rows.system_relative.path);
    assert!(system_rom_directory.join(&system_relative.path).is_file());
}
