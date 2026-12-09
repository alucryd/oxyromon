use super::*;
use crate::test_support::{TestEnv, rom_hashes, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let shared = b"shared-parent-rom-payload";
    let parent_prog = b"parent-prog-payload-0001";
    let clone_a_prog = b"clone-a-prog-payload-0002";
    let clone_b_own = b"clone-b-own-payload-0003";

    let (s_sz, s_crc, s_md5, s_sha1) = rom_hashes(shared);
    let (p_sz, p_crc, p_md5, p_sha1) = rom_hashes(parent_prog);
    let (a_sz, a_crc, a_md5, a_sha1) = rom_hashes(clone_a_prog);
    let (b_sz, b_crc, b_md5, b_sha1) = rom_hashes(clone_b_own);

    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>Arcade Recover And Expand</name>
		<description>Arcade Recover And Expand</description>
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
		<description>Clone A Loose</description>
		<rom name="shared.rom" size="{s_sz}" crc="{s_crc}" md5="{s_md5}" sha1="{s_sha1}" merge="shared.rom" status="verified" />
		<rom name="prog.rom" size="{a_sz}" crc="{a_crc}" md5="{a_md5}" sha1="{a_sha1}" status="verified" />
	</machine>
	<machine name="clone_b">
		<description>Standalone Partial</description>
		<rom name="own.rom" size="{b_sz}" crc="{b_crc}" md5="{b_md5}" sha1="{b_sha1}" status="verified" />
		<rom name="dup.rom" size="{s_sz}" crc="{s_crc}" md5="{s_md5}" sha1="{s_sha1}" status="verified" />
	</machine>
</datafile>
"#
    );
    let dat_path = env.tmp_directory.join("recover_expand.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    let parent_src = staging.join("parent.zip");
    write_zip(
        &parent_src,
        &[("shared.rom", shared), ("prog.rom", parent_prog)],
        CompressionMethod::Deflated,
    );
    let clone_a_loose = staging.join("prog.rom");
    std::fs::write(&clone_a_loose, clone_a_prog).unwrap();
    let clone_b_loose = staging.join("own.rom");
    std::fs::write(&clone_b_loose, clone_b_own).unwrap();

    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        parent_src.to_str().unwrap(),
        clone_a_loose.to_str().unwrap(),
        clone_b_loose.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // Rebuilding to NON_MERGED recovers clone_b's missing dup.rom from parent.zip
    // and expands loose clone_a by extracting shared.rom from parent.zip.
    env.run(&["rebuild-roms", "--all", "-m", "NON_MERGED"])
        .await
        .unwrap();

    let system_dir = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    assert_eq!(
        std::fs::read(system_dir.join("clone_a").join("shared.rom")).unwrap(),
        shared
    );
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let clone_b = games.iter().find(|g| g.name == "clone_b").unwrap();
    assert_eq!(clone_b.completion, Completion::Full as i64);
}
