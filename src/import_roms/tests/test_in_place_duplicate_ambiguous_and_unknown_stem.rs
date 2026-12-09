use super::merged_fixture::*;
use super::*;
use crate::test_support::{TestEnv, rom_hashes, with_target_crc32};

/// A ZIP named after no game is skipped, identical duplicate members link
/// once, and colliding same-CRC members with different bytes leave their ROM
/// unlinked.
#[tokio::test]
async fn test() {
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

    // 2. Duplicate identical members ("bios.rom" and "bios/bios.rom") -> warned and linked.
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
        dup_bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 1);
    assert_eq!(romfiles[0].path, "bios.zip");

    // 3. Ambiguous conflicting same-CRC members ("prog.rom" vs "parent/prog.rom"):
    //    shared.rom links, while ambiguous prog.rom is skipped.
    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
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
        parent_zip.to_str().unwrap(),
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
