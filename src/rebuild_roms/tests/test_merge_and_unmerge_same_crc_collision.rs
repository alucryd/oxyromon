use super::*;
use crate::test_support::{TestEnv, rom_hashes, with_target_crc32, write_zip};
use std::fs::File;
use std::io::Read;
use zip::{CompressionMethod, ZipArchive};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0xDEAD_BEEFu32;
    let shared = b"shared-parent-rom-payload";
    let parent_prog = with_target_crc32(b"parent-same-crc-dat-", target_crc);
    let clone_a_prog = with_target_crc32(b"cloneA-same-crc-dat-", target_crc);
    let clone_b_prog = with_target_crc32(b"cloneB-same-crc-dat-", target_crc);
    assert_eq!(crc32fast::hash(&parent_prog), target_crc);
    assert_eq!(crc32fast::hash(&clone_a_prog), target_crc);
    assert_eq!(crc32fast::hash(&clone_b_prog), target_crc);

    let (s_sz, s_crc, s_md5, s_sha1) = rom_hashes(shared);
    let (p_sz, p_crc, p_md5, p_sha1) = rom_hashes(&parent_prog);
    let (a_sz, a_crc, a_md5, a_sha1) = rom_hashes(&clone_a_prog);
    let (b_sz, b_crc, b_md5, b_sha1) = rom_hashes(&clone_b_prog);

    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>Arcade Merge Split Collision</name>
		<description>Arcade Merge Split Collision</description>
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
    let dat_path = env.tmp_directory.join("merge_split_collision.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    let parent_src = staging.join("parent.zip");
    let clone_a_src = staging.join("clone_a.zip");
    let clone_b_src = staging.join("clone_b.zip");
    write_zip(
        &parent_src,
        &[("shared.rom", shared), ("prog.rom", &parent_prog)],
        CompressionMethod::Deflated,
    );
    write_zip(
        &clone_a_src,
        &[("prog.rom", &clone_a_prog)],
        CompressionMethod::Deflated,
    );
    write_zip(
        &clone_b_src,
        &[("prog.rom", &clone_b_prog)],
        CompressionMethod::Deflated,
    );

    env.run(&[
        "import-roms",
        "-s",
        &system.name,
        parent_src.to_str().unwrap(),
        clone_a_src.to_str().unwrap(),
        clone_b_src.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // Merge: colliding same-CRC ROMs must be kept under clone_a/ and clone_b/.
    env.run(&["rebuild-roms", "--all", "-m", "MERGED"])
        .await
        .unwrap();
    let system_dir = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let merged_entries = parse_archive_entries(system_dir.join("parent.zip"))
        .await
        .unwrap();
    let mut names: Vec<&str> = merged_entries.iter().map(|(p, _, _)| p.as_str()).collect();
    names.sort_unstable();
    assert_eq!(
        names,
        vec![
            "clone_a/prog.rom",
            "clone_b/prog.rom",
            "prog.rom",
            "shared.rom"
        ]
    );

    // Split back: each game must receive its exact distinct prog.rom bytes, and
    // parent.zip must retain its own prog.rom while pruning the clone entries.
    env.run(&["rebuild-roms", "--all", "-m", "SPLIT"])
        .await
        .unwrap();

    let read_entry = |zip_name: &str, entry_name: &str| {
        let mut archive = ZipArchive::new(File::open(system_dir.join(zip_name)).unwrap()).unwrap();
        let mut buf = Vec::new();
        archive
            .by_name(entry_name)
            .unwrap()
            .read_to_end(&mut buf)
            .unwrap();
        buf
    };
    assert_eq!(read_entry("parent.zip", "prog.rom"), parent_prog);
    assert_eq!(read_entry("clone_a.zip", "prog.rom"), clone_a_prog);
    assert_eq!(read_entry("clone_b.zip", "prog.rom"), clone_b_prog);

    let parent_after = parse_archive_entries(system_dir.join("parent.zip"))
        .await
        .unwrap();
    let mut parent_names: Vec<&str> = parent_after.iter().map(|(p, _, _)| p.as_str()).collect();
    parent_names.sort_unstable();
    assert_eq!(parent_names, vec!["prog.rom", "shared.rom"]);
}
