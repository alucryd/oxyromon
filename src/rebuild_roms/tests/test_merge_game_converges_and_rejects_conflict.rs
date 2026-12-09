use super::*;
use crate::test_support::{TestEnv, rom_hashes, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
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
            CompressionMethod::Deflated,
        );
        write_zip(
            &clone_src,
            &[("prog.rom", clone_prog)],
            CompressionMethod::Deflated,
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
        CompressionMethod::Deflated,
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
        CompressionMethod::Deflated,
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
