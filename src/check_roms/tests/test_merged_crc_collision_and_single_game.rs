use crate::database::find_romfiles_by_system_id;
use crate::test_support::{TestEnv, rom_hashes, with_target_crc32, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0x55AA_1234u32;
    let shared = b"shared-parent-rom-payload";
    let parent_prog = with_target_crc32(b"parent-prog-same-crc--", target_crc);
    let clone_prog = with_target_crc32(b"cloneA-prog-same-crc--", target_crc);
    let (s_sz, s_crc, s_md5, s_sha1) = rom_hashes(shared);
    let (p_sz, p_crc, p_md5, p_sha1) = rom_hashes(&parent_prog);
    let (c_sz, c_crc, c_md5, c_sha1) = rom_hashes(&clone_prog);

    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>Arcade Check Collision</name>
		<description>Arcade Check Collision</description>
		<version>20261206</version>
		<date>20261206</date>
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
		<rom name="prog.rom" size="{c_sz}" crc="{c_crc}" md5="{c_md5}" sha1="{c_sha1}" status="verified" />
	</machine>
</datafile>
"#
    );
    let dat_path = env.tmp_directory.join("check_collision.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    let parent_src = staging.join("parent.zip");
    let clone_src = staging.join("clone_a.zip");
    write_zip(
        &parent_src,
        &[("shared.rom", shared), ("prog.rom", &parent_prog)],
        CompressionMethod::Stored,
    );
    write_zip(
        &clone_src,
        &[("prog.rom", &clone_prog)],
        CompressionMethod::Stored,
    );

    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        parent_src.to_str().unwrap(),
        clone_src.to_str().unwrap(),
    ])
    .await
    .unwrap();
    env.run(&["rebuild-roms", "--all", "-m", "MERGED"])
        .await
        .unwrap();

    // Full check and single-game subset checks on the merged archive must all pass.
    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    env.run(&["check-roms", "-s", &system.name, "-g", "parent"])
        .await
        .unwrap();
    env.run(&["check-roms", "-s", &system.name, "-g", "clone_a"])
        .await
        .unwrap();

    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 1);
    assert!(!romfiles[0].path.contains("Trash"));

    // Corrupting the clone's colliding member must fail the check and trash the archive.
    let archive_path = env.romfile_path(&romfiles[0]);
    let mut bytes = std::fs::read(&archive_path).unwrap();
    let offset = bytes
        .windows(clone_prog.len())
        .position(|w| w == clone_prog.as_slice())
        .unwrap();
    bytes[offset] ^= 0xff;
    std::fs::write(&archive_path, &bytes).unwrap();

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    let romfiles_after = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles_after.len(), 1);
    assert!(romfiles_after[0].path.contains("Trash"));
}
