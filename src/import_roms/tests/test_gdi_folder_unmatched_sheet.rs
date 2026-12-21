use crate::test_support::{SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given a GDI folder whose sheet was written again with CRLF line endings, so that
    // it matches no game while its tracks and IP.BIN still do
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
    let game = &set.games[0];
    let gdi_path = game.folder.join("disc.gdi");
    let sheet = String::from_utf8(game.gdi_content.clone()).unwrap();
    std::fs::write(&gdi_path, sheet.replace('\n', "\r\n")).unwrap();
    let system = env.system().await;
    let game_directory = env.system_directory(&system).await.join("Game A");

    // when
    env.run(&["import-roms", "-u", "skip", game.folder.to_str().unwrap()])
        .await
        .unwrap();

    // then its other files are imported one by one, the sheet left where it was
    assert_eq!(env.romfiles().await.len(), 4);
    for name in ["track01.bin", "track02.raw", "track03.bin", "IP.BIN"] {
        let path = game_directory.join(name);
        assert!(path.is_file(), "missing {}", path.display());
        assert!(!game.folder.join(name).exists());
    }
    assert!(gdi_path.is_file());
}
