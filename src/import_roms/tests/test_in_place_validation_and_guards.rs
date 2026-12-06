use super::merged_fixture::*;
use super::*;
use crate::test_support::{TestEnv, with_target_crc32};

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

    let err = env
        .run(&[
            "import-roms",
            "--system",
            "Arcade%",
            "--in-place",
            bios_zip.to_str().unwrap(),
        ])
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("single arcade system"),
        "unexpected error: {err:#}"
    );

    for conflicting in ["--extract", "--trash", "--delete"] {
        assert!(
            subcommand()
                .try_get_matches_from(["import-roms", "--in-place", conflicting, "bios.zip"])
                .is_err(),
            "--in-place must conflict with {conflicting}"
        );
    }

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

    for unsupported in [
        Merging::NonMerged,
        Merging::FullNonMerged,
        Merging::FullMerged,
    ] {
        update_system_merging(&mut env.connection, arcade_one.id, unsupported).await;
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
    }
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
async fn test_skips_non_zip_extension_and_skips_auto_convert_in_place() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo AutoConvert");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let bak_zip = env.rom_directory.join("parent.bak");
    write_zstd_zip(
        &bak_zip,
        &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
    );
    let fake_zip = env.rom_directory.join("clone_sub.zip");
    std::fs::write(&fake_zip, b"not actually a zip archive").unwrap();
    let upper_zip = env.rom_directory.join("clone_shared.ZIP");
    write_zstd_zip(&upper_zip, &[("extra.rom", CLONE_SHARED_EXTRA_ROM)]);
    let trashed_zip = env.rom_directory.join("Trash").join("parent.zip");
    write_zstd_zip(
        &trashed_zip,
        &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
    );
    let parent_zip = env.rom_directory.join("parent.zip");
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
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);
    let parent_bytes_before = std::fs::read(&parent_zip).unwrap();
    let bios_bytes_before = std::fs::read(&bios_zip).unwrap();

    env.set_string("PREFER_FORMAT", "ORIGINAL", system.id).await;

    // Even without --as-is and with PREFER_FORMAT=ORIGINAL, --in-place skips
    // auto-conversion so merged and single-game ZIPs remain untouched on disk;
    // parent.bak, fake clone_sub.zip, uppercase clone_shared.ZIP, and Trash/parent.zip are skipped.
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

    assert_eq!(std::fs::read(&parent_zip).unwrap(), parent_bytes_before);
    assert_eq!(std::fs::read(&bios_zip).unwrap(), bios_bytes_before);

    let mut paths: Vec<String> = find_romfiles_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .map(|rf| rf.path)
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        vec!["bios.zip".to_string(), "parent.zip".to_string()],
        "only lowercase valid ZIPs should be adopted and preserved without auto-conversion"
    );

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    for game in &games {
        assert_eq!(
            game.completion,
            Completion::Full as i64,
            "game {} must remain Full with its ZIP untouched",
            game.name
        );
    }
}

#[tokio::test]
async fn test_skips_trash_on_direct_file_arguments_and_nested_trash_dirs() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Trash Guard");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let root_trash_zip = env.rom_directory.join("Trash").join("parent.zip");
    let nested_trash_zip = env
        .rom_directory
        .join("OtherSystem")
        .join("Trash")
        .join("parent.zip");
    for zip_path in [&root_trash_zip, &nested_trash_zip] {
        write_zstd_zip(
            zip_path,
            &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
        );
    }

    // Direct file arguments inside root Trash/ or any nested Trash/ must be skipped.
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        root_trash_zip.to_str().unwrap(),
        nested_trash_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .is_empty(),
        "direct Trash file arguments must not be adopted"
    );

    // Passing Trash/ itself or walking ROM_DIRECTORY with a nested Trash/ must also skip them.
    let root_trash_dir = env.rom_directory.join("Trash");
    let rom_dir = env.rom_directory.clone();
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        root_trash_dir.to_str().unwrap(),
        rom_dir.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .is_empty(),
        "nested Trash directories must not be adopted"
    );
    assert!(root_trash_zip.is_file());
    assert!(nested_trash_zip.is_file());
}

#[tokio::test]
async fn test_duplicate_ambiguous_corrupt_and_unknown_stem_zips() {
    use crate::test_support::rom_hashes;

    let mut env = TestEnv::new().await;
    let target_crc = 0x1357_2468u32;
    let prog_a = with_target_crc32(b"ambig-crc-only-progA", target_crc);
    let prog_b = with_target_crc32(b"ambig-crc-only-progB", target_crc);
    let (s_sz, s_crc, s_md5, s_sha1) = rom_hashes(SHARED_ROM);
    let (b_sz, b_crc, b_md5, b_sha1) = rom_hashes(BIOS_ROM);
    let (p_sz, p_crc, _, _) = rom_hashes(&prog_a);

    // CRC-only prog.rom lets two colliding same-CRC members with different bytes
    // both match the DAT row, exercising the ambiguous-member rejection path.
    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>FBNeo Edge Guards</name>
		<description>FBNeo Edge Guards</description>
		<version>20261206</version>
		<date>20261206</date>
		<author>Test</author>
	</header>
	<machine name="bios" isbios="yes">
		<description>BIOS</description>
		<rom name="bios.rom" size="{b_sz}" crc="{b_crc}" md5="{b_md5}" sha1="{b_sha1}" status="verified" />
	</machine>
	<machine name="parent">
		<description>Parent</description>
		<rom name="shared.rom" size="{s_sz}" crc="{s_crc}" md5="{s_md5}" sha1="{s_sha1}" status="verified" />
		<rom name="prog.rom" size="{p_sz}" crc="{p_crc}" status="verified" />
	</machine>
</datafile>
"#
    );
    let dat_path = env.tmp_directory.join("edge_guards.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // 1. Unknown game stem -> skipped cleanly.
    let unknown_zip = env.rom_directory.join("no_such_game.zip");
    write_zstd_zip(&unknown_zip, &[("bios.rom", BIOS_ROM)]);

    // 2. Corrupt/truncated ZIP with valid ZIP magic -> error logged, skipped cleanly.
    let corrupt_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(&corrupt_zip, &[("shared.rom", SHARED_ROM)]);
    let mut bytes = std::fs::read(&corrupt_zip).unwrap();
    bytes.truncate(bytes.len() / 2);
    std::fs::write(&corrupt_zip, &bytes).unwrap();

    // 3. Duplicate identical members ("bios.rom" and "bios/bios.rom") -> warned and linked.
    let dup_bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(
        &dup_bios_zip,
        &[("bios.rom", BIOS_ROM), ("bios/bios.rom", BIOS_ROM)],
    );

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        unknown_zip.to_str().unwrap(),
        corrupt_zip.to_str().unwrap(),
        dup_bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 1);
    assert_eq!(romfiles[0].path, "bios.zip");

    // 4. Ambiguous conflicting same-CRC members ("prog.rom" vs "parent/prog.rom"):
    //    shared.rom links, while ambiguous prog.rom is skipped.
    write_zstd_zip(
        &corrupt_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", &prog_a),
            ("parent/prog.rom", &prog_b),
        ],
    );
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        corrupt_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let parent = games.iter().find(|g| g.name == "parent").unwrap();
    assert_eq!(parent.completion, Completion::Partial as i64);
    let own_roms = find_roms_by_game_id_no_parents(&mut env.connection, parent.id).await;
    assert!(
        own_roms
            .iter()
            .find(|r| r.name == "shared.rom")
            .unwrap()
            .romfile_id
            .is_some()
    );
    assert!(
        own_roms
            .iter()
            .find(|r| r.name == "prog.rom")
            .unwrap()
            .romfile_id
            .is_none(),
        "ambiguous colliding members must not be linked"
    );
}
