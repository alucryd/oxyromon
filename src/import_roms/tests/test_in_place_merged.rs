use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;
use zip::CompressionMethod;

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

#[tokio::test]
async fn test_split_clone_override_and_unsafe_members() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Split Clone");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // 1. Adopting a split-only parent.zip + standalone clone_sub.zip (with bundled
    //    inherited/BIOS/unsafe members) keeps Merging::Split.
    let parent_zip = env.rom_directory.join("parent.zip");
    let clone_zip = env.rom_directory.join("clone_sub.zip");
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("../evil.rom", PARENT_PROG_ROM),
            ("/abs.rom", SHARED_ROM),
        ],
    );
    write_zstd_zip(
        &clone_zip,
        &[
            ("bios.rom", BIOS_ROM),
            ("shared.rom", SHARED_ROM),
            ("prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
        ],
    );
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
        clone_zip.to_str().unwrap(),
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert_eq!(
        find_system_by_id(&mut env.connection, system.id)
            .await
            .merging,
        Merging::Split as i64
    );
    let clone_rf = find_romfile_by_file(&mut env.connection, Some(system.id), &clone_zip)
        .await
        .unwrap()
        .unwrap();
    let parent_rf = find_romfile_by_file(&mut env.connection, Some(system.id), &parent_zip)
        .await
        .unwrap()
        .unwrap();

    // 2. Replace parent.zip with a merged ZIP holding clone_sub's ROMs:
    //    without --force, already-linked clone_sub ROMs stay on clone_sub.zip;
    //    with --force, they re-link to parent.zip and switch system to Merged.
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("clone_sub/prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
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
    let clone_game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|g| g.name == "clone_sub")
        .unwrap();
    assert!(
        find_roms_by_game_id_no_parents(&mut env.connection, clone_game.id)
            .await
            .iter()
            .all(|r| r.romfile_id == Some(clone_rf.id))
    );

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        "--force",
        parent_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_roms_by_game_id_no_parents(&mut env.connection, clone_game.id)
            .await
            .iter()
            .all(|r| r.romfile_id == Some(parent_rf.id))
    );
    assert_eq!(
        find_system_by_id(&mut env.connection, system.id)
            .await
            .merging,
        Merging::Merged as i64
    );
}

#[tokio::test]
async fn test_multi_archive_split_to_merged_promotion_in_single_run() {
    use crate::test_support::rom_hashes;

    let mut env = TestEnv::new().await;
    let rom_xml = |name: &str, data: &[u8], merge: Option<&str>| {
        let (size, crc, md5, sha1) = rom_hashes(data);
        let merge_attr = merge
            .map(|m| format!(r#" merge="{m}""#))
            .unwrap_or_default();
        format!(
            r#"		<rom name="{name}" size="{size}" crc="{crc}" md5="{md5}" sha1="{sha1}"{merge_attr} status="verified" />"#
        )
    };
    let parent_a_rom = b"multi-run-parent-a-rom-0001";
    let clone_a_rom = b"multi-run-clone-a-rom-0002";
    let parent_b_rom = b"multi-run-parent-b-rom-0003";
    let clone_b_rom = b"multi-run-clone-b-rom-0004";
    let xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>FBNeo Multi Archive</name>
		<description>FBNeo Multi Archive</description>
		<version>20261206</version>
		<date>20261206</date>
		<author>Test</author>
	</header>
	<machine name="parent_a">
		<description>Parent A</description>
{pa}
	</machine>
	<machine name="clone_a" cloneof="parent_a">
		<description>Clone A</description>
{pa_merge}
{ca}
	</machine>
	<machine name="parent_b">
		<description>Parent B</description>
{pb}
	</machine>
	<machine name="clone_b" cloneof="parent_b">
		<description>Clone B</description>
{pb_merge}
{cb}
	</machine>
</datafile>
"#,
        pa = rom_xml("a.rom", parent_a_rom, None),
        pa_merge = rom_xml("a.rom", parent_a_rom, Some("a.rom")),
        ca = rom_xml("ca.rom", clone_a_rom, None),
        pb = rom_xml("b.rom", parent_b_rom, None),
        pb_merge = rom_xml("b.rom", parent_b_rom, Some("b.rom")),
        cb = rom_xml("cb.rom", clone_b_rom, None),
    );
    let dat_path = env.tmp_directory.join("multi_archive.dat");
    std::fs::write(&dat_path, xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    assert_eq!(system.merging, Merging::Split as i64);

    // parent_a.zip is merged (holds clone_a's ROM), parent_b.zip holds only parent_b's ROM.
    let parent_a_zip = env.rom_directory.join("parent_a.zip");
    let parent_b_zip = env.rom_directory.join("parent_b.zip");
    write_zstd_zip(
        &parent_a_zip,
        &[("a.rom", parent_a_rom), ("ca.rom", clone_a_rom)],
    );
    write_zstd_zip(&parent_b_zip, &[("b.rom", parent_b_rom)]);

    // Verify InPlaceIndex updates its in-memory merging state on parent_a.zip
    // before parent_b.zip is processed in the same run.
    let progress_bar = get_progress_bar(0, get_none_progress_style());
    let mut index = in_place::InPlaceIndex::load(&mut env.connection, &system).await;
    assert_eq!(index.merging(), Merging::Split as i64);
    in_place::import_archive_in_place(
        &mut env.connection,
        &progress_bar,
        &system,
        &mut index,
        CommonRomfile::from_path(&parent_a_zip).unwrap(),
        false,
    )
    .await
    .unwrap();
    assert_eq!(
        index.merging(),
        Merging::Merged as i64,
        "in-memory merging state must flip to Merged immediately after parent_a.zip"
    );
    assert_eq!(
        find_system_by_id(&mut env.connection, system.id)
            .await
            .merging,
        Merging::Merged as i64
    );

    // Reset back to a fresh Split DB state and run both archives in a single CLI command.
    let mut env2 = TestEnv::new().await;
    let dat_path2 = env2.tmp_directory.join("multi_archive.dat");
    std::fs::write(&dat_path2, std::fs::read(&dat_path).unwrap()).unwrap();
    env2.run(&["import-dats", "--arcade", dat_path2.to_str().unwrap()])
        .await
        .unwrap();
    let system2 = env2.system().await;
    assert_eq!(system2.merging, Merging::Split as i64);

    let parent_a_zip2 = env2.rom_directory.join("parent_a.zip");
    let parent_b_zip2 = env2.rom_directory.join("parent_b.zip");
    write_zstd_zip(
        &parent_a_zip2,
        &[("a.rom", parent_a_rom), ("ca.rom", clone_a_rom)],
    );
    write_zstd_zip(&parent_b_zip2, &[("b.rom", parent_b_rom)]);

    env2.run(&[
        "import-roms",
        "--system",
        &system2.name,
        "--in-place",
        parent_a_zip2.to_str().unwrap(),
        parent_b_zip2.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let updated = find_system_by_id(&mut env2.connection, system2.id).await;
    assert_eq!(updated.merging, Merging::Merged as i64);
    let games = find_games_by_system_id(&mut env2.connection, system2.id).await;
    let completion = |name: &str| games.iter().find(|g| g.name == name).unwrap().completion;
    assert_eq!(completion("parent_a"), Completion::Full as i64);
    assert_eq!(completion("clone_a"), Completion::Full as i64);
    assert_eq!(completion("parent_b"), Completion::Full as i64);
    assert_eq!(completion("clone_b"), Completion::None as i64);
}
