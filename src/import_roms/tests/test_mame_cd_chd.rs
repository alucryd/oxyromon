use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let system = import_mame_cd_dat(&mut env).await;
    let system_directory = env.system_directory(&system).await;
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;

    // when
    env.import_roms(&[&chd_path]).await;

    // then
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);

    let rom = &roms[0];
    let romfile = &romfiles[0];
    assert_eq!(rom.name, "cap-33s-2.v1");
    assert_eq!(
        romfile.path,
        system_directory
            .join("sfiii3")
            .join("cap-33s-2.v1.chd")
            .strip_prefix(&env.rom_directory)
            .unwrap()
            .as_os_str()
            .to_str()
            .unwrap(),
    );
    assert!(env.romfile_path(romfile).is_file());
    assert_eq!(rom.romfile_id, Some(romfile.id));
}
