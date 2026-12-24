use super::strip_header_support::*;
use super::*;
use crate::test_support::{TestEnv, rom_entry};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system_a = import_headered_nes_rom(&mut env).await;

    // Import a second system containing a managed file with the same ROM name
    let other_payload: Vec<u8> = (0u8..=255u8).rev().collect();
    let system_b_name = "Nintendo - Nintendo Entertainment System (Other)";
    let other_dat = format!(
        "<?xml version=\"1.0\"?>\n<datafile>\n\t<header>\n\t\t<name>{system_b_name}</name>\n\t\t<description>{system_b_name}</description>\n\t\t<version>20261209</version>\n\t</header>\n\t<game name=\"Test Game (USA, Europe)\">\n\t\t<description>Test Game (USA, Europe)</description>\n{}\t</game>\n</datafile>\n",
        rom_entry(EXPORTED_NES_ROM, &other_payload),
    );
    let other_dat_path = env.tmp_directory.join("other.dat");
    std::fs::write(&other_dat_path, other_dat).unwrap();
    env.run(&["import-dats", other_dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let system_b = find_system_by_name(&mut env.connection, system_b_name)
        .await
        .unwrap();
    // in a directory of its own, where System A's ROM does not have its place
    env.set_bool("GROUP_SUBSYSTEMS", false, system_b.id).await;

    let other_rom_src = env.tmp_directory.join(EXPORTED_NES_ROM);
    std::fs::write(&other_rom_src, &other_payload).unwrap();
    env.run(&[
        "import-roms",
        "-s",
        system_b_name,
        other_rom_src.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let system_b_romfiles = find_romfiles_by_system_id(&mut env.connection, system_b.id).await;
    assert_eq!(system_b_romfiles.len(), 1);
    let system_b_rom = env.romfile_path(&system_b_romfiles[0]);
    let system_b_dir = system_b_rom.parent().unwrap().to_path_buf();
    assert_eq!(std::fs::read(&system_b_rom).unwrap(), other_payload);

    // Exporting System A into System B's library directory must refuse to overwrite System B's ROM
    let err = env
        .run(&[
            "export-roms",
            "-s",
            &system_a.name,
            "-f",
            "ORIGINAL",
            "--strip-header",
            "-d",
            system_b_dir.to_str().unwrap(),
        ])
        .await
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("Refusing to overwrite managed library file"),
        "{}",
        err
    );
    assert_eq!(std::fs::read(&system_b_rom).unwrap(), other_payload);
    assert!(!has_part_files(&system_b_dir));

    // Convert System B to ZIP and verify ZIP export from System A also refuses to overwrite it
    env.run(&["convert-roms", "-s", system_b_name, "-f", "ZIP", "-a"])
        .await
        .unwrap();
    let system_b_zip_romfiles = find_romfiles_by_system_id(&mut env.connection, system_b.id).await;
    assert_eq!(system_b_zip_romfiles.len(), 1);
    let system_b_zip = env.romfile_path(&system_b_zip_romfiles[0]);
    assert_eq!(
        read_zip_entries(&system_b_zip),
        vec![(EXPORTED_NES_ROM.to_owned(), other_payload.clone())]
    );

    let err = env
        .run(&[
            "export-roms",
            "-s",
            &system_a.name,
            "-f",
            "ZIP",
            "--strip-header",
            "-d",
            system_b_dir.to_str().unwrap(),
        ])
        .await
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("Refusing to overwrite managed library file"),
        "{}",
        err
    );
    assert_eq!(
        read_zip_entries(&system_b_zip),
        vec![(EXPORTED_NES_ROM.to_owned(), other_payload)]
    );
    assert!(!has_part_files(&system_b_dir));
    assert!(!has_staging_dirs(&system_b_dir));
}
