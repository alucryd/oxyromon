use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given: a loose GDI game with IP.BIN
    let mut env = TestEnv::new().await;
    let game_fixture = loose_gdi_game(&mut env, "Loose Game (USA)", 61).await;
    let system = env.system().await;
    let system_dir = env.system_directory(&system).await;
    let game_dir = system_dir.join("Loose Game (USA)");
    let chd_path = system_dir.join("Loose Game (USA).chd");
    let gdi_path = game_dir.join("disc.gdi");
    let ip_path = game_dir.join("IP.BIN");
    let original_ip_bytes = std::fs::read(&ip_path).unwrap();

    // when
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then: CHD created at system root, .gdi + IP.BIN preserved, loose tracks deleted
    assert!(chd_path.is_file());
    assert!(gdi_path.is_file());
    assert!(ip_path.is_file());
    assert!(!game_dir.join("track01.bin").exists());
    assert!(!game_dir.join("track02.raw").exists());
    assert!(!game_dir.join("track03.bin").exists());
    assert_eq!(std::fs::read(&gdi_path).unwrap(), game_fixture.gdi_content);
    assert_eq!(std::fs::read(&ip_path).unwrap(), original_ip_bytes);

    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"));
    }
}
