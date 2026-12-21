use super::*;
use crate::test_support::{TestEnv, damage_hunk};

/// A GDI game in a CHD, its sheet and IP.BIN loose, with the CHD's and IP.BIN's paths.
async fn gdi_chd_game(env: &mut TestEnv) -> (PathBuf, PathBuf) {
    loose_gdi_game(env, "Loose Game (USA)", 61).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let system = env.system().await;
    let system_dir = env.system_directory(&system).await;
    (
        system_dir.join("Loose Game (USA).chd"),
        system_dir.join("Loose Game (USA)").join("IP.BIN"),
    )
}

#[tokio::test]
async fn test_companion() {
    // given
    let mut env = TestEnv::new().await;
    let (_, ip_path) = gdi_chd_game(&mut env).await;

    // when: corrupt IP.BIN and run check-roms
    let ip_romfile_before = env
        .romfiles()
        .await
        .into_iter()
        .find(|rf| rf.path.ends_with("IP.BIN"))
        .unwrap();
    env.corrupt(&ip_path).await;
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then: IP.BIN is moved to Trash, while .chd and .gdi stay valid
    let romfiles_after_ip_corrupt = env.romfiles().await;
    let ip_after = romfiles_after_ip_corrupt
        .iter()
        .find(|rf| rf.id == ip_romfile_before.id)
        .unwrap();
    assert!(
        ip_after.path.contains("/Trash/"),
        "corrupted IP.BIN must be moved to Trash, got {}",
        ip_after.path
    );
    for rf in &romfiles_after_ip_corrupt {
        if rf.id != ip_romfile_before.id {
            assert!(
                !rf.path.contains("/Trash/"),
                "unrelated romfile unexpectedly trashed: {}",
                rf.path
            );
        }
    }
}

#[tokio::test]
async fn test_chd() {
    // given
    let mut env = TestEnv::new().await;
    let (chd_path, _) = gdi_chd_game(&mut env).await;

    // when: corrupt a hunk of the CHD and run check-roms
    let chd_romfile_before = env
        .romfiles()
        .await
        .into_iter()
        .find(|rf| rf.path.ends_with(".chd"))
        .unwrap();
    let chd_bytes = std::fs::read(&chd_path).unwrap();
    std::fs::write(&chd_path, damage_hunk(chd_bytes)).unwrap();
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then: .chd is moved to Trash while .gdi and IP.BIN remain valid
    let romfiles_after_chd_corrupt = env.romfiles().await;
    let chd_after = romfiles_after_chd_corrupt
        .iter()
        .find(|rf| rf.id == chd_romfile_before.id)
        .unwrap();
    assert!(
        chd_after.path.contains("/Trash/"),
        "corrupted CHD must be moved to Trash, got {}",
        chd_after.path
    );
    for rf in &romfiles_after_chd_corrupt {
        if rf.id != chd_romfile_before.id {
            assert!(
                !rf.path.contains("/Trash/"),
                "unrelated romfile unexpectedly trashed: {}",
                rf.path
            );
        }
    }
}
