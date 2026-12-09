use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// A corrupt ZIP named on the command line fails `--in-place`, as it fails
/// every other import mode, while a directory walk reports it and goes on to
/// adopt the ZIPs beside it.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Corrupt");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // cut in half, the ZIP keeps its magic but loses its central directory
    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
        &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
    );
    let mut bytes = std::fs::read(&parent_zip).unwrap();
    bytes.truncate(bytes.len() / 2);
    std::fs::write(&parent_zip, &bytes).unwrap();
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);

    let err = env
        .run(&[
            "import-roms",
            "--system",
            &system.name,
            "--in-place",
            parent_zip.to_str().unwrap(),
        ])
        .await
        .unwrap_err();
    assert!(
        format!("{err:#}").contains("parent.zip"),
        "unexpected error: {err:#}"
    );
    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .is_empty()
    );

    let rom_dir = env.rom_directory.clone();
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        rom_dir.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let romfiles = find_romfiles_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(romfiles.len(), 1);
    assert_eq!(romfiles[0].path, "bios.zip");
    assert_eq!(std::fs::read(&parent_zip).unwrap(), bytes);
}
