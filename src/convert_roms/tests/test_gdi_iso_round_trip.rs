use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv, rom_hashes};
use std::collections::HashSet;

#[tokio::test]
async fn test_iso_round_trip_reversed_dat_order() {
    // given: 2048-byte .iso data tracks + .raw audio track with DAT ROMs reversed
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Iso Game (USA)",
            data_ext: "iso",
            data_sector_size: 2048,
            seed: 22,
            reverse_dat_order: true,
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
    let game_dir = system_dir.join("Iso Game (USA)");

    // when: ZIP -> CHD
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();

    // then
    let chd_path = system_dir.join("Iso Game (USA).chd");
    let gdi_path = game_dir.join("disc.gdi");
    assert!(chd_path.is_file());
    assert!(gdi_path.is_file());
    assert_eq!(std::fs::read(&gdi_path).unwrap(), game_fixture.gdi_content);

    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"));
    }

    // when: CHD -> ORIGINAL
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then: exact .iso filenames, 2048-byte sector sizes, and exact hashes restored
    assert!(!chd_path.exists());
    let entries = dir_entry_names(&game_dir);
    assert!(entries.contains("disc.gdi"));
    assert!(entries.contains("track01.iso"));
    assert!(entries.contains("track02.raw"));
    assert!(entries.contains("track03.iso"));
    for (name, (expected_size, expected_sha1)) in &game_fixture.file_hashes {
        let data = std::fs::read(game_dir.join(name)).unwrap();
        let (size, _, _, sha1) = rom_hashes(&data);
        assert_eq!(size as u64, *expected_size, "size mismatch for {name}");
        assert_eq!(sha1, *expected_sha1, "sha1 mismatch for {name}");
    }

    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"));
    }

    // when: ORIGINAL -> ZIP
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();

    // then
    let zip_path = system_dir.join("Iso Game (USA).zip");
    assert!(zip_path.is_file());
    assert!(!game_dir.exists());
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert!(!env.single_romfile().await.path.contains("/Trash/"));
}

#[tokio::test]
async fn test_mixed_case_gdi_and_iso_preserved() {
    // given: uppercase .GDI, .ISO, and companion IP.BIN with reversed DAT order
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Mixed Case (Japan)",
            gdi_name: "DISC.GDI",
            data_ext: "ISO",
            data_sector_size: 2048,
            companion_name: Some("IP.BIN"),
            seed: 33,
            reverse_dat_order: true,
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
    let game_dir = system_dir.join("Mixed Case (Japan)");

    // when the ZIP goes to CHD
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let entries = dir_entry_names(&game_dir);
    assert!(entries.contains("DISC.GDI"), "entries: {entries:?}");
    assert!(entries.contains("IP.BIN"), "entries: {entries:?}");
    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"));
    }

    // when the CHD goes back to its original files
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let entries = dir_entry_names(&game_dir);
    for expected in [
        "DISC.GDI",
        "IP.BIN",
        "track01.ISO",
        "track02.raw",
        "track03.ISO",
    ] {
        assert!(
            entries.contains(expected),
            "expected exact filename {expected} in {entries:?}"
        );
    }

    // when the loose files, named in upper case, go to CHD
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    assert!(system_dir.join("Mixed Case (Japan).chd").is_file());
    let entries = dir_entry_names(&game_dir);
    assert_eq!(
        entries,
        HashSet::from(["DISC.GDI".to_owned(), "IP.BIN".to_owned()])
    );
    env.run(&["check-roms", "-a"]).await.unwrap();
    for romfile in env.romfiles().await {
        assert!(!romfile.path.contains("/Trash/"));
    }

    // when the CHD goes to 7Z
    env.run(&["convert-roms", "-f", "7Z", "-a"]).await.unwrap();
    assert!(system_dir.join("Mixed Case (Japan).7z").is_file());
    assert!(!game_dir.exists());
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert!(!env.single_romfile().await.path.contains("/Trash/"));
}
