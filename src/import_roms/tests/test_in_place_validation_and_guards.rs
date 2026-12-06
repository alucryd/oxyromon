use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test_preconditions_and_guards() {
    let mut env = TestEnv::new().await;
    let dat_a = write_merged_arcade_dat(&env.tmp_directory, "Arcade One");
    let dat_b = write_merged_arcade_dat(&env.tmp_directory, "Arcade Two");
    env.run(&["import-dats", "--arcade", dat_a.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["import-dats", "--arcade", dat_b.to_str().unwrap()])
        .await
        .unwrap();
    env.import_dats(&["Test System (20200721).dat"]).await;

    let systems = find_systems(&mut env.connection).await;
    let arcade_one = systems.iter().find(|s| s.name == "Arcade One").unwrap();
    let arcade_two = systems.iter().find(|s| s.name == "Arcade Two").unwrap();
    let console = systems.iter().find(|s| s.name == "Test System").unwrap();

    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);

    assert!(
        env.run(&["import-roms", "--in-place", bios_zip.to_str().unwrap()])
            .await
            .is_err()
    );

    assert!(
        env.run(&[
            "import-roms",
            "--system",
            "Arcade",
            "--in-place",
            bios_zip.to_str().unwrap(),
        ])
        .await
        .is_err()
    );

    assert!(
        env.run(&[
            "import-roms",
            "--system",
            &console.name,
            "--in-place",
            bios_zip.to_str().unwrap(),
        ])
        .await
        .is_err()
    );

    update_system_merging(&mut env.connection, arcade_one.id, Merging::NonMerged).await;
    assert!(
        env.run(&[
            "import-roms",
            "--system",
            &arcade_one.name,
            "--in-place",
            bios_zip.to_str().unwrap(),
        ])
        .await
        .is_err()
    );
    update_system_merging(&mut env.connection, arcade_one.id, Merging::Split).await;

    let outside_zip = env.tmp_directory.join("outside").join("bios.zip");
    write_zstd_zip(&outside_zip, &[("bios.rom", BIOS_ROM)]);
    env.run(&[
        "import-roms",
        "--system",
        &arcade_one.name,
        "--in-place",
        outside_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, arcade_one.id)
            .await
            .is_empty()
    );
    assert!(outside_zip.exists());

    env.run(&[
        "import-roms",
        "--system",
        &arcade_one.name,
        "--in-place",
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(
        find_romfiles_by_system_id(&mut env.connection, arcade_one.id)
            .await
            .len(),
        1
    );

    env.run(&[
        "import-roms",
        "--system",
        &arcade_two.name,
        "--in-place",
        "--force",
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, arcade_two.id)
            .await
            .is_empty()
    );
    let owned_by_one = find_romfiles_by_system_id(&mut env.connection, arcade_one.id).await;
    assert_eq!(owned_by_one.len(), 1);
    assert_eq!(owned_by_one[0].system_id, Some(arcade_one.id));
}

#[tokio::test]
async fn test_rejects_crc_only_match_when_sha1_disagrees() {
    let mut env = TestEnv::new().await;
    let target_crc = 0xCAFE_BABEu32;
    let expected_prog = with_target_crc32(b"expected-prog-data--", target_crc);
    let wrong_prog_same_crc = with_target_crc32(b"tampered-prog-data--", target_crc);
    assert_eq!(expected_prog.len(), wrong_prog_same_crc.len());
    assert_eq!(
        crc32fast::hash(&expected_prog),
        crc32fast::hash(&wrong_prog_same_crc)
    );
    assert_ne!(expected_prog, wrong_prog_same_crc);

    let dat_path = write_custom_merged_arcade_dat(
        &env.tmp_directory,
        "FBNeo Hash Check",
        &expected_prog,
        CLONE_SUB_PROG_ROM,
    );
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", &wrong_prog_same_crc),
        ],
    );

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let parent = games.iter().find(|g| g.name == "parent").unwrap();
    assert_eq!(parent.completion, Completion::Partial as i64);

    let own_roms = find_roms_by_game_id_no_parents(&mut env.connection, parent.id).await;
    let shared = own_roms.iter().find(|r| r.name == "shared.rom").unwrap();
    let prog = own_roms.iter().find(|r| r.name == "prog.rom").unwrap();
    assert!(shared.romfile_id.is_some());
    assert!(
        prog.romfile_id.is_none(),
        "CRC-only match with wrong SHA1/MD5 must not be linked"
    );
}

#[tokio::test]
async fn test_extension_guards_and_uppercase_zip() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Ext Check");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let bak_zip = env.rom_directory.join("parent.bak");
    write_zstd_zip(
        &bak_zip,
        &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
    );

    let upper_zip = env.rom_directory.join("bios.ZIP");
    write_zstd_zip(&upper_zip, &[("bios.rom", BIOS_ROM)]);

    let rom_dir = env.rom_directory.clone();
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        rom_dir.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 1, "parent.bak must not be adopted");
    assert_eq!(romfiles[0].path, "bios.ZIP");

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    let romfiles_after_check = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles_after_check.len(), 1);
    assert_eq!(romfiles_after_check[0].path, "bios.ZIP");

    let out_dir = env.tmp_directory.join("out_upper");
    std::fs::create_dir_all(&out_dir).unwrap();
    env.run(&[
        "export-roms",
        "-f",
        "ORIGINAL",
        "-s",
        &system.name,
        "-d",
        out_dir.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(
        std::fs::read(out_dir.join("bios").join("bios.rom")).unwrap(),
        BIOS_ROM
    );

    env.run(&["convert-roms", "-f", "ORIGINAL", "-s", &system.name])
        .await
        .unwrap();
    let converted_roms = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(converted_roms.len(), 1);
    assert!(converted_roms[0].path.ends_with("bios.rom"));
}
