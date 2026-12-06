use super::*;
use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Rebuild Flat");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // Place merged parent.zip directly under ROM_DIRECTORY (not <system_name>/parent.zip)
    let parent_zip = env.rom_directory.join("parent.zip");
    let bios_zip = env.rom_directory.join("bios.zip");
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

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(
        find_system_by_id(&mut env.connection, system.id)
            .await
            .merging,
        Merging::Merged as i64
    );

    env.run(&["rebuild-roms", "--all", "-m", "SPLIT"])
        .await
        .unwrap();

    let updated_system = find_system_by_id(&mut env.connection, system.id).await;
    assert_eq!(updated_system.merging, Merging::Split as i64);

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let parent = games.iter().find(|g| g.name == "parent").unwrap();
    let clone_sub = games.iter().find(|g| g.name == "clone_sub").unwrap();
    let clone_shared = games.iter().find(|g| g.name == "clone_shared").unwrap();

    let parent_roms = find_roms_by_game_id_no_parents(&mut env.connection, parent.id).await;
    let clone_sub_roms = find_roms_by_game_id_no_parents(&mut env.connection, clone_sub.id).await;
    let clone_shared_roms =
        find_roms_by_game_id_no_parents(&mut env.connection, clone_shared.id).await;

    let parent_rf_id = parent_roms[0].romfile_id.unwrap();
    let clone_sub_rf_id = clone_sub_roms[0].romfile_id.unwrap();
    let clone_shared_rf_id = clone_shared_roms[0].romfile_id.unwrap();

    assert_ne!(
        clone_sub_rf_id, parent_rf_id,
        "clone_sub ROMs must move into their own split ZIP"
    );
    assert_ne!(
        clone_shared_rf_id, parent_rf_id,
        "clone_shared ROMs must move into their own split ZIP"
    );
    let clone_sub_rf = find_romfile_by_id(&mut env.connection, clone_sub_rf_id).await;
    let clone_shared_rf = find_romfile_by_id(&mut env.connection, clone_shared_rf_id).await;
    assert!(clone_sub_rf.path.ends_with("clone_sub.zip"));
    assert!(clone_shared_rf.path.ends_with("clone_shared.zip"));
}

#[tokio::test]
async fn test_unmerge_colliding_clones_same_crc() {
    let mut env = TestEnv::new().await;
    let target_crc = 0xDEAD_BEEFu32;
    let parent_prog = with_target_crc32(b"parent-same-crc-dat-", target_crc);
    let clone_a_prog = with_target_crc32(b"cloneA-same-crc-dat-", target_crc);
    let clone_b_prog = with_target_crc32(b"cloneB-same-crc-dat-", target_crc);
    assert_eq!(crc32fast::hash(&parent_prog), target_crc);
    assert_eq!(crc32fast::hash(&clone_a_prog), target_crc);
    assert_eq!(crc32fast::hash(&clone_b_prog), target_crc);

    let (p_sz, p_crc, p_md5, p_sha1) = hash_tuple(&parent_prog);
    let (a_sz, a_crc, a_md5, a_sha1) = hash_tuple(&clone_a_prog);
    let (b_sz, b_crc, b_md5, b_sha1) = hash_tuple(&clone_b_prog);
    let (s_sz, s_crc, s_md5, s_sha1) = hash_tuple(SHARED_ROM);

    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>FBNeo Prune Collision</name>
		<description>FBNeo Prune Collision</description>
		<version>20261205</version>
		<date>20261205</date>
		<author>Test</author>
	</header>
	<machine name="parent">
		<description>Parent</description>
		<rom name="shared.rom" size="{s_sz}" crc="{s_crc}" md5="{s_md5}" sha1="{s_sha1}" status="verified" />
		<rom name="prog.rom" size="{p_sz}" crc="{p_crc}" md5="{p_md5}" sha1="{p_sha1}" status="verified" />
	</machine>
	<machine name="clone_a" cloneof="parent" romof="parent">
		<description>Clone A</description>
		<rom name="shared.rom" size="{s_sz}" crc="{s_crc}" md5="{s_md5}" sha1="{s_sha1}" merge="shared.rom" status="verified" />
		<rom name="prog.rom" size="{a_sz}" crc="{a_crc}" md5="{a_md5}" sha1="{a_sha1}" status="verified" />
	</machine>
	<machine name="clone_b" cloneof="parent" romof="parent">
		<description>Clone B</description>
		<rom name="shared.rom" size="{s_sz}" crc="{s_crc}" md5="{s_md5}" sha1="{s_sha1}" merge="shared.rom" status="verified" />
		<rom name="prog.rom" size="{b_sz}" crc="{b_crc}" md5="{b_md5}" sha1="{b_sha1}" status="verified" />
	</machine>
</datafile>
"#
    );
    let dat_path = env.tmp_directory.join("prune_collision.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", &parent_prog),
            ("clone_a/prog.rom", &clone_a_prog),
            ("clone_b/prog.rom", &clone_b_prog),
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

    env.run(&["rebuild-roms", "--all", "-m", "SPLIT"])
        .await
        .unwrap();

    let system_dir = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let mut za =
        zip::ZipArchive::new(std::fs::File::open(system_dir.join("clone_a.zip")).unwrap()).unwrap();
    let mut zb =
        zip::ZipArchive::new(std::fs::File::open(system_dir.join("clone_b.zip")).unwrap()).unwrap();
    let mut buf_a = Vec::new();
    let mut buf_b = Vec::new();
    std::io::Read::read_to_end(&mut za.by_name("prog.rom").unwrap(), &mut buf_a).unwrap();
    std::io::Read::read_to_end(&mut zb.by_name("prog.rom").unwrap(), &mut buf_b).unwrap();
    assert_eq!(buf_a, clone_a_prog);
    assert_eq!(buf_b, clone_b_prog);
}
