use crate::database::find_romfiles_by_system_id;
use crate::test_support::{TestEnv, rom_hashes, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let rom_data = b"arcade-main-rom-payload-0003";
    let (sz, crc, md5, sha1) = rom_hashes(rom_data);
    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>Arcade Unsafe Unclaimed Member</name>
		<description>Arcade Unsafe Unclaimed Member</description>
		<version>20261206</version>
		<date>20261206</date>
		<author>Test</author>
	</header>
	<machine name="game_a">
		<description>Game A</description>
		<rom name="main.rom" size="{sz}" crc="{crc}" md5="{md5}" sha1="{sha1}" status="verified" />
	</machine>
</datafile>
"#
    );
    let dat_path = env.tmp_directory.join("arcade_unsafe_unclaimed.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    let src = staging.join("game_a.zip");
    write_zip(&src, &[("main.rom", rom_data)], CompressionMethod::Stored);
    env.run(&["import-roms", "-s", &system.name, src.to_str().unwrap()])
        .await
        .unwrap();

    // Valid ROM member plus an extra unclaimed path-traversal member: even on
    // arcade systems (which normally only warn on unregistered members), an
    // unsafe traversal path must fail check-roms and move the archive to Trash.
    let romfile = env.single_romfile().await;
    let archive_path = env.romfile_path(&romfile);
    let escaped_dir = env.tmp_directory.join("escaped_unclaimed_dir");
    write_zip(
        &archive_path,
        &[
            ("main.rom", rom_data),
            ("../escaped_unclaimed_dir/extra.txt", b"evil"),
        ],
        CompressionMethod::Stored,
    );

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    let romfiles_after = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles_after.len(), 1);
    assert!(
        romfiles_after[0].path.contains("Trash"),
        "arcade archive with unclaimed traversal member must fail check-roms"
    );
    assert!(!escaped_dir.exists());
}
