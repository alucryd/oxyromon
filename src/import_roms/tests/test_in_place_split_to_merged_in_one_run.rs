use super::merged_fixture::*;
use super::*;
use crate::test_support::{TestEnv, rom_hashes};

/// A merged parent ZIP switches a Split system to Merged as soon as it is
/// adopted, in the database and in the run's index alike, and a run adopting it
/// with another parent's ZIP leaves every game's completion right.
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
