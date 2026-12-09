use super::*;
use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::{TestEnv, rom_hashes};

/// When a system switches to `Merged` after adopting one merged parent ZIP,
/// split clone ZIPs that remain separate archives are still sorted alongside
/// their parents while merged clones follow their parent's ZIP.
#[tokio::test]
async fn test() {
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
    let parent_a_rom = b"mixed-sort-parent-a-rom-0001";
    let clone_a_rom = b"mixed-sort-clone-a-rom-0002";
    let parent_b_rom = b"mixed-sort-parent-b-rom-0003";
    let clone_b_rom = b"mixed-sort-clone-b-rom-0004";
    let xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>FBNeo Mixed Merged Sort</name>
		<description>FBNeo Mixed Merged Sort</description>
		<version>20261209</version>
		<date>20261209</date>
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
    let dat_path = env.tmp_directory.join("mixed_merged_sort.dat");
    std::fs::write(&dat_path, xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // 1. Register split parent_b.zip + clone_b.zip directly under ROM_DIRECTORY.
    let parent_b_zip = env.rom_directory.join("parent_b.zip");
    let clone_b_zip = env.rom_directory.join("clone_b.zip");
    write_zstd_zip(&parent_b_zip, &[("b.rom", parent_b_rom)]);
    write_zstd_zip(&clone_b_zip, &[("cb.rom", clone_b_rom)]);
    let clone_b_bytes = std::fs::read(&clone_b_zip).unwrap();

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_b_zip.to_str().unwrap(),
        clone_b_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(
        find_system_by_id(&mut env.connection, system.id)
            .await
            .merging,
        Merging::Split as i64
    );

    // 2. Adopt merged parent_a.zip (holds clone_a's ROM), promoting the system to Merged.
    let parent_a_zip = env.rom_directory.join("parent_a.zip");
    write_zstd_zip(
        &parent_a_zip,
        &[("a.rom", parent_a_rom), ("ca.rom", clone_a_rom)],
    );
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_a_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let updated_system = find_system_by_id(&mut env.connection, system.id).await;
    assert_eq!(updated_system.merging, Merging::Merged as i64);

    // 3. Sort with clone stubs enabled: all real ZIPs move into the system
    //    directory, clone_a gets a stub beside parent_a.zip, and split
    //    clone_b.zip moves with its real contents rather than being left behind.
    set_bool(
        &mut env.connection,
        "ARCADE_CLONE_STUBS",
        true,
        Some(system.id),
    )
    .await;
    env.run(&["sort-roms", "--all", "-y"]).await.unwrap();

    let system_dir = get_system_directory(&mut env.connection, &updated_system)
        .await
        .unwrap();
    assert!(system_dir.join("parent_a.zip").is_file());
    assert!(system_dir.join("parent_b.zip").is_file());
    assert!(system_dir.join("clone_b.zip").is_file());
    assert_eq!(
        std::fs::read(system_dir.join("clone_b.zip")).unwrap(),
        clone_b_bytes
    );
    assert_eq!(
        std::fs::read(system_dir.join("clone_a.zip")).unwrap(),
        EMPTY_ZIP
    );
    assert!(!parent_a_zip.exists());
    assert!(!parent_b_zip.exists());
    assert!(!clone_b_zip.exists());
}
