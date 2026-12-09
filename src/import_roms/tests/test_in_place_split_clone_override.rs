use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// Split parent and clone ZIPs adopt in place and keep the system Split, unsafe
/// member paths skipped; a merged parent ZIP replacing them takes over the
/// clone's ROMs only with `--force`, which switches the system to Merged.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Split Clone");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    // 1. Adopting a split-only parent.zip + standalone clone_sub.zip (with bundled
    //    inherited/BIOS/unsafe members) keeps Merging::Split.
    let parent_zip = env.rom_directory.join("parent.zip");
    let clone_zip = env.rom_directory.join("clone_sub.zip");
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("../evil.rom", PARENT_PROG_ROM),
            ("/abs.rom", SHARED_ROM),
        ],
    );
    write_zstd_zip(
        &clone_zip,
        &[
            ("bios.rom", BIOS_ROM),
            ("shared.rom", SHARED_ROM),
            ("prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
        ],
    );
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);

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

    assert_eq!(
        find_system_by_id(&mut env.connection, system.id)
            .await
            .merging,
        Merging::Split as i64
    );
    let clone_rf = find_romfile_by_file(&mut env.connection, Some(system.id), &clone_zip)
        .await
        .unwrap()
        .unwrap();
    let parent_rf = find_romfile_by_file(&mut env.connection, Some(system.id), &parent_zip)
        .await
        .unwrap()
        .unwrap();

    // 2. Replace parent.zip with a merged ZIP holding clone_sub's ROMs:
    //    without --force, already-linked clone_sub ROMs stay on clone_sub.zip;
    //    with --force, they re-link to parent.zip and switch system to Merged.
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("clone_sub/prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
        ],
    );
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let clone_game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|g| g.name == "clone_sub")
        .unwrap();
    assert!(
        find_roms_by_game_id_no_parents(&mut env.connection, clone_game.id)
            .await
            .iter()
            .all(|r| r.romfile_id == Some(clone_rf.id))
    );

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        "--force",
        parent_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_roms_by_game_id_no_parents(&mut env.connection, clone_game.id)
            .await
            .iter()
            .all(|r| r.romfile_id == Some(parent_rf.id))
    );
    assert_eq!(
        find_system_by_id(&mut env.connection, system.id)
            .await
            .merging,
        Merging::Merged as i64
    );
}
