use super::*;
use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::TestEnv;

/// A flat adopted `parent.zip` whose parent has no ROMs of its own is found
/// through its clone's linked ROMs, so `rebuild-roms -m SPLIT` still splits it.
#[tokio::test]
async fn test() {
    use crate::test_support::rom_hashes;

    let mut env = TestEnv::new().await;
    let (b_sz, b_crc, b_md5, b_sha1) = rom_hashes(BIOS_ROM);
    let (c_sz, c_crc, c_md5, c_sha1) = rom_hashes(CLONE_ONLY_ROM);
    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>FBNeo Empty Parent</name>
		<description>FBNeo Empty Parent</description>
		<version>20261206</version>
		<date>20261206</date>
		<author>Test</author>
	</header>
	<machine name="bios" isbios="yes">
		<description>BIOS</description>
		<rom name="bios.rom" size="{b_sz}" crc="{b_crc}" md5="{b_md5}" sha1="{b_sha1}" status="verified" />
	</machine>
	<machine name="parent" romof="bios">
		<description>Parent With Only BIOS</description>
		<rom name="bios.rom" size="{b_sz}" crc="{b_crc}" md5="{b_md5}" sha1="{b_sha1}" merge="bios.rom" status="verified" />
	</machine>
	<machine name="clone_a" cloneof="parent" romof="bios">
		<description>Clone A</description>
		<rom name="bios.rom" size="{b_sz}" crc="{b_crc}" md5="{b_md5}" sha1="{b_sha1}" merge="bios.rom" status="verified" />
		<rom name="clone_only.rom" size="{c_sz}" crc="{c_crc}" md5="{c_md5}" sha1="{c_sha1}" status="verified" />
	</machine>
</datafile>
"#
    );
    let dat_path = env.tmp_directory.join("empty_parent.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let bios_zip = env.rom_directory.join("bios.zip");
    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);
    write_zstd_zip(&parent_zip, &[("clone_only.rom", CLONE_ONLY_ROM)]);

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        bios_zip.to_str().unwrap(),
        parent_zip.to_str().unwrap(),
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
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let clone_a = games.iter().find(|g| g.name == "clone_a").unwrap();
    let clone_roms = find_roms_by_game_id_no_parents(&mut env.connection, clone_a.id).await;
    let clone_rf = find_romfile_by_id(&mut env.connection, clone_roms[0].romfile_id.unwrap()).await;
    assert!(clone_rf.path.ends_with("clone_a.zip"));
}
