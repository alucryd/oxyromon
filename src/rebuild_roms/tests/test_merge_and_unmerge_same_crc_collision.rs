use super::*;
use crate::test_support::{TestEnv, rom_hashes, with_target_crc32};
use std::fs::File;
use std::io::{Read, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

fn write_zip(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    let file = File::create(path).unwrap();
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, data) in entries {
        writer.start_file(*name, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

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
    );
    write_zip(&clone_a_src, &[("prog.rom", &clone_a_prog)]);
    write_zip(&clone_b_src, &[("prog.rom", &clone_b_prog)]);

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

#[tokio::test]
async fn test_rebuild_recovers_missing_rom_from_zip_and_expands_loose_clone() {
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

#[tokio::test]
async fn test_merge_game_converges_and_rejects_conflicting_clone_entry() {
    let make_env = |name: &'static str| async move {
        let mut env = TestEnv::new().await;
        let shared = b"shared-parent-rom-payload";
        let parent_prog = b"parent-prog-payload-aaaa";
        let clone_prog = b"clone-prog-payload-bbbb!";
        let (s_sz, s_crc, s_md5, s_sha1) = rom_hashes(shared);
        let (p_sz, p_crc, p_md5, p_sha1) = rom_hashes(parent_prog);
        let (c_sz, c_crc, c_md5, c_sha1) = rom_hashes(clone_prog);
        let dat_xml = format!(
            r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>{name}</name>
		<description>{name}</description>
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
        let dat_path = env.tmp_directory.join("converge.dat");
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
            &[("shared.rom", shared), ("prog.rom", parent_prog)],
        );
        write_zip(&clone_src, &[("prog.rom", clone_prog)]);
        env.run(&[
            "import-roms",
            "-s",
            &system.name,
            parent_src.to_str().unwrap(),
            clone_src.to_str().unwrap(),
        ])
        .await
        .unwrap();
        let system_dir = get_system_directory(&mut env.connection, &system)
            .await
            .unwrap();
        (env, system, system_dir, shared, parent_prog, clone_prog)
    };

    // 1. Convergent retry: parent.zip already holds matching clone_a/prog.rom.
    let (mut env, system, system_dir, shared, parent_prog, clone_prog) =
        make_env("Arcade Converge").await;
    write_zip(
        &system_dir.join("parent.zip"),
        &[
            ("shared.rom", shared),
            ("prog.rom", parent_prog),
            ("clone_a/prog.rom", clone_prog),
        ],
    );
    env.run(&["rebuild-roms", "--all", "-m", "MERGED"])
        .await
        .unwrap();
    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 1);
    assert!(romfiles[0].path.ends_with("parent.zip"));

    // 2. Conflicting entry: parent.zip already holds different bytes at clone_a/prog.rom.
    let (mut env2, _system2, system_dir2, shared2, parent_prog2, _clone_prog2) =
        make_env("Arcade Conflict").await;
    write_zip(
        &system_dir2.join("parent.zip"),
        &[
            ("shared.rom", shared2),
            ("prog.rom", parent_prog2),
            ("clone_a/prog.rom", b"corrupt-conflicting-bytes"),
        ],
    );
    let err = env2
        .run(&["rebuild-roms", "--all", "-m", "MERGED"])
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("already holds another"),
        "unexpected error: {err:#}"
    );
}
