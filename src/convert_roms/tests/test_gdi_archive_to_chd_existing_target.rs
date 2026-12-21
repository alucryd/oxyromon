use crate::test_support::{SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given two GDI games in archives, a stray file where the first one's sheet would go
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[
            SyntheticGdiSpec {
                game_name: "Game A",
                companion_name: Some("IP.BIN"),
                seed: 11,
                ..Default::default()
            },
            SyntheticGdiSpec {
                game_name: "Game B",
                companion_name: Some("IP.BIN"),
                seed: 22,
                ..Default::default()
            },
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[
        set.games[0].zip_path.as_path(),
        set.games[1].zip_path.as_path(),
    ])
    .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let stray = system_directory.join("Game A").join("disc.gdi");
    std::fs::create_dir(stray.parent().unwrap()).unwrap();
    std::fs::write(&stray, b"stray").unwrap();

    // when
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then the first game is skipped and the second converted
    assert!(system_directory.join("Game A.zip").is_file());
    assert!(!system_directory.join("Game A.chd").exists());
    assert_eq!(std::fs::read(&stray).unwrap(), b"stray");
    assert!(system_directory.join("Game B.chd").is_file());
    assert!(!system_directory.join("Game B.zip").exists());
    assert!(system_directory.join("Game B").join("disc.gdi").is_file());
}
