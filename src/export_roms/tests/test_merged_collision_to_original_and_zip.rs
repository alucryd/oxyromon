use crate::test_support::{TestEnv, rom_hashes, with_target_crc32, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0x55AA_1234u32;
    let shared = b"shared-parent-rom-payload";
    let parent_prog = with_target_crc32(b"parent-prog-same-crc--", target_crc);
    let clone_prog = with_target_crc32(b"cloneS-prog-same-crc--", target_crc);
    assert_eq!(parent_prog.len(), clone_prog.len());
    assert_eq!(crc32fast::hash(&parent_prog), crc32fast::hash(&clone_prog));
    assert_ne!(parent_prog, clone_prog);

    let (s_sz, s_crc, s_md5, s_sha1) = rom_hashes(shared);
    let (p_sz, p_crc, p_md5, p_sha1) = rom_hashes(&parent_prog);
    let (c_sz, c_crc, c_md5, c_sha1) = rom_hashes(&clone_prog);

    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>Arcade Export Collision</name>
		<description>Arcade Export Collision</description>
		<version>20261206</version>
		<date>20261206</date>
		<author>Test</author>
	</header>
	<machine name="parent">
		<description>Parent</description>
		<rom name="shared.rom" size="{s_sz}" crc="{s_crc}" md5="{s_md5}" sha1="{s_sha1}" status="verified" />
		<rom name="prog.rom" size="{p_sz}" crc="{p_crc}" md5="{p_md5}" sha1="{p_sha1}" status="verified" />
	</machine>
	<machine name="clone_sub" cloneof="parent" romof="parent">
		<description>Clone Sub</description>
		<rom name="shared.rom" size="{s_sz}" crc="{s_crc}" md5="{s_md5}" sha1="{s_sha1}" merge="shared.rom" status="verified" />
		<rom name="prog.rom" size="{c_sz}" crc="{c_crc}" md5="{c_md5}" sha1="{c_sha1}" status="verified" />
	</machine>
</datafile>
"#
    );
    let dat_path = env.tmp_directory.join("export_collision.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let staging = env.tmp_directory.join("staging");
    std::fs::create_dir_all(&staging).unwrap();
    let parent_src = staging.join("parent.zip");
    let clone_src = staging.join("clone_sub.zip");
    write_zip(
        &parent_src,
        &[("shared.rom", shared), ("prog.rom", &parent_prog)],
        CompressionMethod::Deflated,
    );
    write_zip(
        &clone_src,
        &[("prog.rom", &clone_prog)],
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
    env.run(&["rebuild-roms", "--all", "-m", "MERGED"])
        .await
        .unwrap();

    let out_original = env.tmp_directory.join("out_original");
    std::fs::create_dir_all(&out_original).unwrap();
    env.run(&[
        "export-roms",
        "-f",
        "ORIGINAL",
        "-s",
        &system.name,
        "-d",
        out_original.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert_eq!(
        std::fs::read(out_original.join("parent").join("prog.rom")).unwrap(),
        parent_prog
    );
    assert_eq!(
        std::fs::read(out_original.join("parent").join("shared.rom")).unwrap(),
        shared
    );
    assert_eq!(
        std::fs::read(out_original.join("clone_sub").join("prog.rom")).unwrap(),
        clone_prog
    );

    let out_zip = env.tmp_directory.join("out_zip");
    std::fs::create_dir_all(&out_zip).unwrap();
    env.run(&[
        "export-roms",
        "-f",
        "ZIP",
        "-s",
        &system.name,
        "-d",
        out_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let romfile = env.single_romfile().await;
    assert_eq!(
        std::fs::read(out_zip.join("parent.zip")).unwrap(),
        std::fs::read(env.romfile_path(&romfile)).unwrap()
    );
}
