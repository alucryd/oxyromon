use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;
use zip::CompressionMethod;

/// `--in-place` adopts a merged Zstandard set where it sits, in the system's own
/// `ROM_DIRECTORY`: the ZIPs keep their bytes, empty and non-ZIP files are left
/// alone, the system switches to Merged, and `check-roms` and `sort-roms` handle
/// the adopted ZIPs afterwards.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Test");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let library_dir = env.rom_directory.join("fbneo_lib");
    std::fs::create_dir_all(&library_dir).unwrap();
    env.set_system_rom_directory(&system, &library_dir).await;

    let parent_zip = library_dir.join("parent.zip");
    let bios_zip = library_dir.join("bios.zip");
    let empty_file = library_dir.join("empty.bin");
    let note_file = library_dir.join("notes.txt");

    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("clone_sub/prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
            ("extra.rom", CLONE_SHARED_EXTRA_ROM),
        ],
    );
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);
    std::fs::write(&empty_file, b"").unwrap();
    std::fs::write(&note_file, b"keep me untouched").unwrap();

    let parent_bytes_before = std::fs::read(&parent_zip).unwrap();
    let bios_bytes_before = std::fs::read(&bios_zip).unwrap();
    let parent_manifest_before = zip_manifest(&parent_zip);
    let bios_manifest_before = zip_manifest(&bios_zip);
    assert!(
        parent_manifest_before
            .iter()
            .all(|(_, m)| *m == CompressionMethod::Zstd)
    );

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        library_dir.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert_eq!(std::fs::read(&parent_zip).unwrap(), parent_bytes_before);
    assert_eq!(std::fs::read(&bios_zip).unwrap(), bios_bytes_before);
    assert_eq!(zip_manifest(&parent_zip), parent_manifest_before);
    assert_eq!(zip_manifest(&bios_zip), bios_manifest_before);
    assert!(empty_file.exists());
    assert_eq!(std::fs::read(&note_file).unwrap(), b"keep me untouched");

    let updated_system = find_system_by_id(&mut env.connection, system.id).await;
    assert_eq!(updated_system.merging, Merging::Merged as i64);
    assert_eq!(updated_system.completion, Completion::Full as i64);

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games.len(), 4);
    for game in &games {
        assert_eq!(
            game.completion,
            Completion::Full as i64,
            "game {} should be Full",
            game.name
        );
    }

    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 2);
    let parent_rf = romfiles.iter().find(|r| r.path == "parent.zip").unwrap();
    let bios_rf = romfiles.iter().find(|r| r.path == "bios.zip").unwrap();

    for game in &games {
        let own_roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
        let expected_rf_id = if game.name == "bios" {
            bios_rf.id
        } else {
            parent_rf.id
        };
        for rom in own_roms {
            assert_eq!(
                rom.romfile_id,
                Some(expected_rf_id),
                "rom {}.{} should link to expected romfile",
                game.name,
                rom.name
            );
        }
    }

    // Post-adoption check-roms must pass on the Zstd merged archive with colliding members.
    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .iter()
            .all(|rf| !rf.path.contains("Trash"))
    );

    // Once adopted, sort-roms manages the ZIPs as ordinary oxyROMon files and
    // moves them into the system directory when they sit outside it.
    env.run(&["sort-roms", "--all", "-y"]).await.unwrap();
    let system_dir = get_system_directory(&mut env.connection, &updated_system)
        .await
        .unwrap();
    assert!(system_dir.join("parent.zip").is_file());
    assert!(system_dir.join("bios.zip").is_file());
    assert!(!parent_zip.exists());
    assert!(!bios_zip.exists());
}
