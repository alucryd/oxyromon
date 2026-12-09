use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// A ZIP holding a member whose path is unsafe, climbing out with `..` by
/// either separator or absolute, is left alone, as `check-roms` would move it
/// to the trash.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Unsafe");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("../evil.rom", PARENT_PROG_ROM),
        ],
    );
    let clone_zip = env.rom_directory.join("clone_sub.zip");
    write_zstd_zip(
        &clone_zip,
        &[
            ("prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
            ("..\\evil.rom", CLONE_SUB_PROG_ROM),
        ],
    );
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM), ("/abs.rom", BIOS_ROM)]);
    let before: Vec<Vec<u8>> = [&parent_zip, &clone_zip, &bios_zip]
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
        clone_zip.to_str().unwrap(),
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .is_empty(),
        "a ZIP with an unsafe member must not be adopted"
    );
    let after: Vec<Vec<u8>> = [&parent_zip, &clone_zip, &bios_zip]
        .iter()
        .map(|path| std::fs::read(path).unwrap())
        .collect();
    assert_eq!(after, before);
}
