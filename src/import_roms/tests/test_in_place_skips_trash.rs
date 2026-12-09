use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// ZIPs inside a `Trash` directory, at the root of `ROM_DIRECTORY` or nested,
/// are skipped whether named on the command line or found by a directory walk.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Trash Guard");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let root_trash_zip = env.rom_directory.join("Trash").join("parent.zip");
    let nested_trash_zip = env
        .rom_directory
        .join("OtherSystem")
        .join("Trash")
        .join("parent.zip");
    for zip_path in [&root_trash_zip, &nested_trash_zip] {
        write_zstd_zip(
            zip_path,
            &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
        );
    }

    // Direct file arguments inside root Trash/ or any nested Trash/ must be skipped.
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        root_trash_zip.to_str().unwrap(),
        nested_trash_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .is_empty(),
        "direct Trash file arguments must not be adopted"
    );

    // Passing Trash/ itself or walking ROM_DIRECTORY with a nested Trash/ must also skip them.
    let root_trash_dir = env.rom_directory.join("Trash");
    let rom_dir = env.rom_directory.clone();
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        root_trash_dir.to_str().unwrap(),
        rom_dir.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .is_empty(),
        "nested Trash directories must not be adopted"
    );
    assert!(root_trash_zip.is_file());
    assert!(nested_trash_zip.is_file());
}
