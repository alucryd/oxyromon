use super::*;
use crate::test_support::chd_sha1;

#[tokio::test]
async fn test() {
    // given a system of ROMs and one of CHDs, which GROUP_SUBSYSTEMS gives one
    // directory, and so one folder for the game both list
    let (mut env, staged) = TestEnv::with_staged_arcade_games(false).await;
    env.import_roms(&[&staged]).await;
    let system = env.system().await;
    let chd_path = env.fixture("Test Game (USA, Europe) (RDSK).chd").await;
    let chd = std::fs::read(&chd_path).unwrap();
    let sha1 = chd_sha1(&chd_path).await;
    env.import_mame_disk_dat(
        "Arcade (CHDs)",
        &[("game", None, &[("hdd", sha1.as_str())])],
    )
    .await;
    env.import_roms(&[&chd_path]).await;
    let folder = env.system_directory(&system).await.join("game");
    assert!(folder.join("1.rom").is_file());
    assert!(folder.join("hdd.chd").is_file());

    // when
    env.run(&["convert-roms", "-a", "-s", &system.name, "-f", "ZIP"])
        .await
        .unwrap();

    // then
    assert!(folder.with_extension("zip").is_file());
    assert!(!folder.join("1.rom").exists());
    assert!(std::fs::read(folder.join("hdd.chd")).is_ok_and(|data| data == chd));
}
