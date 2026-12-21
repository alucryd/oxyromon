use super::*;
use crate::test_support::{TestEnv, chd_sha1};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let sha1 = chd_sha1(&env.fixture_source("Test Game (USA, Europe) (ISO).chd")).await;

    env.import_mame_disk_dat(
        "Test System (MAME DVD CHD)",
        &[("dvdgame", None, &[("dvdgame_v1.0", &sha1)])],
    )
    .await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let chd_path = env.fixture("Test Game (USA, Europe) (ISO).chd").await;

    // when
    env.import_roms(&[&chd_path]).await;

    // then
    let roms = find_roms_with_romfile_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(roms.len(), 1);
    let romfiles = find_romfiles(&mut env.connection).await;
    assert_eq!(romfiles.len(), 1);

    let rom = &roms[0];
    let romfile = &romfiles[0];
    assert_eq!(rom.name, "dvdgame_v1.0");
    assert_eq!(
        romfile.path,
        system_directory
            .join("dvdgame")
            .join("dvdgame_v1.0.chd")
            .strip_prefix(&env.rom_directory)
            .unwrap()
            .as_os_str()
            .to_str()
            .unwrap(),
    );
    assert!(env.romfile_path(romfile).is_file());
    assert_eq!(rom.romfile_id, Some(romfile.id));
}
