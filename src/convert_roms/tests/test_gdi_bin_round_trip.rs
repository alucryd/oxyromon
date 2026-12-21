use crate::test_support::{SyntheticGdiSpec, TestEnv, rom_hashes};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Test Game (USA)",
            gdi_name: "Test Game (USA).gdi",
            seed: 11,
            ..Default::default()
        }],
    );
    let game_fixture = &set.games[0];
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[game_fixture.zip_path.as_path()]).await;

    let system = env.system().await;
    let system_dir = env.system_directory(&system).await;
    let game_dir = system_dir.join("Test Game (USA)");

    // when: ZIP -> CHD
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then: CHD at system root, original .gdi preserved in game subfolder
    let chd_path = system_dir.join("Test Game (USA).chd");
    let gdi_path = game_dir.join("Test Game (USA).gdi");
    assert!(chd_path.is_file(), "expected CHD at {}", chd_path.display());
    assert!(gdi_path.is_file(), "expected GDI at {}", gdi_path.display());
    assert!(!system_dir.join("Test Game (USA).zip").exists());
    assert_eq!(std::fs::read(&gdi_path).unwrap(), game_fixture.gdi_content);

    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 2);

    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(
            !romfile.path.contains("/Trash/"),
            "unexpected trashed romfile after CHD check: {}",
            romfile.path
        );
    }

    // when: CHD -> ORIGINAL
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then: .chd removed, all tracks + .gdi restored byte-identically
    assert!(!chd_path.exists());
    assert_eq!(std::fs::read(&gdi_path).unwrap(), game_fixture.gdi_content);
    let romfiles = env.romfiles().await;
    assert_eq!(romfiles.len(), 4);
    for (name, (expected_size, expected_sha1)) in &game_fixture.file_hashes {
        let path = game_dir.join(name);
        assert!(path.is_file(), "missing extracted file {}", path.display());
        let data = std::fs::read(&path).unwrap();
        let (size, _, _, sha1) = rom_hashes(&data);
        assert_eq!(size as u64, *expected_size, "size mismatch for {name}");
        assert_eq!(sha1, *expected_sha1, "sha1 mismatch for {name}");
    }

    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(
            !romfile.path.contains("/Trash/"),
            "unexpected trashed romfile after ORIGINAL check: {}",
            romfile.path
        );
    }

    // when: ORIGINAL -> ZIP
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();

    // then: single ZIP, no leftover <game>/ folder
    let zip_path = system_dir.join("Test Game (USA).zip");
    assert!(zip_path.is_file(), "expected ZIP at {}", zip_path.display());
    assert!(
        !game_dir.exists(),
        "leftover game folder still exists: {}",
        game_dir.display()
    );
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.path, env.stored_path(&zip_path));
    let roms = env.roms_with_romfiles(&system).await;
    assert_eq!(roms.len(), 4);
    assert!(roms.iter().all(|rom| rom.romfile_id == Some(romfile.id)));

    env.run(&["check-roms", "-a"]).await.unwrap();
    let romfile = env.single_romfile().await;
    assert!(
        !romfile.path.contains("/Trash/"),
        "unexpected trashed romfile after ZIP check: {}",
        romfile.path
    );
}
