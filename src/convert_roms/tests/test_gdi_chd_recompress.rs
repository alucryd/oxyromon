use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: a GDI game in a CHD, its sheet and IP.BIN loose, and another hunk size set since
    let mut env = TestEnv::new().await;
    let game_fixture = loose_gdi_game(&mut env, "Loose Game (USA)", 61).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let system = env.system().await;
    let system_dir = env.system_directory(&system).await;
    let game_dir = system_dir.join("Loose Game (USA)");
    let chd_path = system_dir.join("Loose Game (USA).chd");
    let gdi_path = game_dir.join("disc.gdi");
    let ip_path = game_dir.join("IP.BIN");
    let original_ip_bytes = std::fs::read(&ip_path).unwrap();
    let hunk_size = || chd_rs::Chd::open(&chd_path).unwrap().info().hunk_size;
    let new_hunk_size = 4 * chd_rs::CD_FRAME_SIZE;
    assert_ne!(hunk_size(), new_hunk_size);
    env.set_string("CHD_CD_HUNK_SIZE", &new_hunk_size.to_string(), system.id)
        .await;

    // when
    env.run(&["convert-roms", "-f", "CHD", "-r", "-a"])
        .await
        .unwrap();

    // then: the CHD is rewritten, GD-ROM layout preserved and check-roms still passes
    assert_eq!(hunk_size(), new_hunk_size);
    assert_eq!(std::fs::read(&gdi_path).unwrap(), game_fixture.gdi_content);
    assert_eq!(std::fs::read(&ip_path).unwrap(), original_ip_bytes);
    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"));
    }
}
