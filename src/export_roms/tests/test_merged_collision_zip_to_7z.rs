use crate::common::{CommonRomfile, FromPath, Persist};
use crate::database::{
    find_games_by_system_id, find_roms_by_game_id_no_parents, update_rom_romfile,
};
use crate::model::RomfileType;
use crate::test_support::{TestEnv, rom_hashes, with_target_crc32, write_zip};
use zip::CompressionMethod;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let target_crc = 0x55AA_1234u32;
    let parent_prog = with_target_crc32(b"parent-prog-same-crc--", target_crc);
    let clone_prog = with_target_crc32(b"cloneS-prog-same-crc--", target_crc);
    let (p_sz, p_crc, p_md5, p_sha1) = rom_hashes(&parent_prog);
    let (c_sz, c_crc, c_md5, c_sha1) = rom_hashes(&clone_prog);

    let dat_xml = format!(
        r#"<?xml version="1.0"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">
<datafile>
	<header>
		<name>Console Cross Format Collision</name>
		<description>Console Cross Format Collision</description>
		<version>20261206</version>
		<date>20261206</date>
		<author>Test</author>
	</header>
	<game name="parent">
		<description>Parent</description>
		<rom name="prog.rom" size="{p_sz}" crc="{p_crc}" md5="{p_md5}" sha1="{p_sha1}" status="verified" />
	</game>
	<game name="clone_sub">
		<description>Clone Sub</description>
		<rom name="prog.rom" size="{c_sz}" crc="{c_crc}" md5="{c_md5}" sha1="{c_sha1}" status="verified" />
	</game>
</datafile>
"#
    );
    let dat_path = env.tmp_directory.join("cross_format_collision.dat");
    std::fs::write(&dat_path, dat_xml).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let shared_zip = env.rom_directory.join("shared.zip");
    write_zip(
        &shared_zip,
        &[
            ("prog.rom", &parent_prog),
            ("clone_sub/prog.rom", &clone_prog),
        ],
        CompressionMethod::Deflated,
    );
    let rf_id = CommonRomfile::from_path(&shared_zip)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            Some(system.id),
        )
        .await
        .unwrap();
    for game in find_games_by_system_id(&mut env.connection, system.id).await {
        for rom in find_roms_by_game_id_no_parents(&mut env.connection, game.id).await {
            update_rom_romfile(&mut env.connection, rom.id, Some(rf_id)).await;
        }
    }
    crate::util::compute_system_completion(&mut env.connection, &env.progress_bar, &system)
        .await
        .unwrap();

    let out_7z = env.tmp_directory.join("out_7z");
    std::fs::create_dir_all(&out_7z).unwrap();
    env.run(&[
        "export-roms",
        "-f",
        "7Z",
        "-s",
        &system.name,
        "-d",
        out_7z.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let parent_7z = out_7z.join("parent.7z");
    let clone_7z = out_7z.join("clone_sub.7z");
    let parent_entries = crate::archive::parse_archive_entries(&parent_7z)
        .await
        .unwrap();
    let clone_entries = crate::archive::parse_archive_entries(&clone_7z)
        .await
        .unwrap();
    assert_eq!(
        parent_entries
            .iter()
            .map(|(p, _, _)| p.as_str())
            .collect::<Vec<_>>(),
        vec!["prog.rom"]
    );
    assert_eq!(
        clone_entries
            .iter()
            .map(|(p, _, _)| p.as_str())
            .collect::<Vec<_>>(),
        vec!["prog.rom"]
    );

    let extract_parent = env.tmp_directory.join("extract_parent");
    let extract_clone = env.tmp_directory.join("extract_clone");
    std::fs::create_dir_all(&extract_parent).unwrap();
    std::fs::create_dir_all(&extract_clone).unwrap();
    sevenz_rust2::decompress_file(&parent_7z, &extract_parent).unwrap();
    sevenz_rust2::decompress_file(&clone_7z, &extract_clone).unwrap();
    assert_eq!(
        std::fs::read(extract_parent.join("prog.rom")).unwrap(),
        parent_prog
    );
    assert_eq!(
        std::fs::read(extract_clone.join("prog.rom")).unwrap(),
        clone_prog
    );
}
