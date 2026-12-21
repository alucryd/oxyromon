use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given a GDI game's CHD, its sheet and IP.BIN left loose, games nested in subfolders
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Game A",
            companion_name: Some("IP.BIN"),
            seed: 11,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;

    let folder = &set.games[0].folder;
    let chd_path = gdi_chd(&env, &folder.join("disc.gdi"), "dump").await;
    for name in ["track01.bin", "track02.raw", "track03.bin"] {
        std::fs::remove_file(folder.join(name)).unwrap();
    }

    // when
    env.import_roms(&[&chd_path]).await;

    // then the CHD lands under its game's name in the system directory
    let chd = system_directory.join("Game A.chd");
    assert!(chd.is_file(), "missing {}", chd.display());

    // when its sheet and IP.BIN are imported and the system sorted
    env.import_roms(&[folder]).await;
    env.run(&["sort-roms", "-a", "-y"]).await.unwrap();

    // then sort-roms puts the CHD in the game's folder beside them
    let game_directory = system_directory.join("Game A");
    assert!(!chd.exists());
    for name in ["Game A.chd", "disc.gdi", "IP.BIN"] {
        let path = game_directory.join(name);
        assert!(path.is_file(), "missing {}", path.display());
    }
    assert_eq!(env.romfiles().await.len(), 3);
}
