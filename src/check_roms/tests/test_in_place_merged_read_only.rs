use crate::database::{find_romfiles_by_system_id, find_roms_by_game_id_no_parents};
use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test_read_only_merged_check_and_single_game_subset() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Check RO");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let library_dir = env.rom_directory.join("fbneo_check_ro");
    std::fs::create_dir_all(&library_dir).unwrap();
    env.set_system_rom_directory(&system, &library_dir).await;

    let parent_zip = library_dir.join("parent.zip");
    let bios_zip = library_dir.join("bios.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("clone_sub/prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
            ("extra.rom", CLONE_SHARED_EXTRA_ROM),
            ("readme.txt", b"unregistered extra member"),
        ],
    );
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);
    let parent_bytes_before = std::fs::read(&parent_zip).unwrap();
    let bios_bytes_before = std::fs::read(&bios_zip).unwrap();

    let _ro = ReadOnlyGuard::lock(&library_dir);

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        library_dir.to_str().unwrap(),
    ])
    .await
    .unwrap();

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    env.run(&["check-roms", "-s", &system.name, "-g", "parent"])
        .await
        .unwrap();
    env.run(&["check-roms", "-s", &system.name, "-g", "clone_sub"])
        .await
        .unwrap();

    assert_eq!(std::fs::read(&parent_zip).unwrap(), parent_bytes_before);
    assert_eq!(std::fs::read(&bios_zip).unwrap(), bios_bytes_before);
    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 2);
    assert!(romfiles.iter().all(|r| !r.path.contains("Trash")));
}

#[tokio::test]
async fn test_corrupt_zip_in_read_only_dir_does_not_crash() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Corrupt RO");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let library_dir = env.rom_directory.join("fbneo_corrupt_ro");
    std::fs::create_dir_all(&library_dir).unwrap();
    env.set_system_rom_directory(&system, &library_dir).await;

    let bios_zip = library_dir.join("bios.zip");
    // Use Stored so flipping a payload byte keeps the central directory parseable
    {
        use std::io::Write;
        let file = std::fs::File::create(&bios_zip).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file(
                "bios.rom",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(BIOS_ROM).unwrap();
        writer.finish().unwrap();
    }

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let mut corrupted = std::fs::read(&bios_zip).unwrap();
    let offset = corrupted
        .windows(BIOS_ROM.len())
        .position(|w| w == BIOS_ROM)
        .unwrap();
    corrupted[offset] ^= 0xff;
    std::fs::write(&bios_zip, &corrupted).unwrap();

    let _ro = ReadOnlyGuard::lock(&library_dir);

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();

    assert!(bios_zip.exists());
    assert_eq!(std::fs::read(&bios_zip).unwrap(), corrupted);
    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 1);
    assert_eq!(romfiles[0].path, "bios.zip");
    let bios_game = crate::database::find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|g| g.name == "bios")
        .unwrap();
    assert_eq!(
        find_roms_by_game_id_no_parents(&mut env.connection, bios_game.id)
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn test_corrupt_zip_in_read_only_subdir_does_not_leak_copy_into_writable_trash() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Corrupt Subdir RO");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // System ROM_DIRECTORY is writable, so <system_dir>/Trash IS writable,
    // while the adopted archive lives inside a read-only subdirectory.
    let ro_sub = env.rom_directory.join("arcade_ro");
    std::fs::create_dir_all(&ro_sub).unwrap();
    let bios_zip = ro_sub.join("bios.zip");
    {
        use std::io::Write;
        let file = std::fs::File::create(&bios_zip).unwrap();
        let mut writer = zip::ZipWriter::new(file);
        writer
            .start_file(
                "bios.rom",
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(BIOS_ROM).unwrap();
        writer.finish().unwrap();
    }

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let mut corrupted = std::fs::read(&bios_zip).unwrap();
    let offset = corrupted
        .windows(BIOS_ROM.len())
        .position(|w| w == BIOS_ROM)
        .unwrap();
    corrupted[offset] ^= 0xff;
    std::fs::write(&bios_zip, &corrupted).unwrap();

    let _ro = ReadOnlyGuard::lock(&ro_sub);

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();

    assert_eq!(std::fs::read(&bios_zip).unwrap(), corrupted);
    let trash_copy = env
        .rom_directory
        .join(&system.name)
        .join("Trash")
        .join("bios.zip");
    assert!(
        !trash_copy.exists(),
        "corrupt archive must not leak an untracked copy into writable Trash"
    );
}
