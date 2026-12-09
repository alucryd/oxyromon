use super::*;
use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::TestEnv;

/// `rebuild-roms -m SPLIT` finds a merged `parent.zip` adopted directly under
/// `ROM_DIRECTORY`, not in the system directory, and splits its clones out.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Rebuild Flat");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("clone_sub/prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
            ("extra.rom", CLONE_SHARED_EXTRA_ROM),
        ],
    );
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        parent_zip.to_str().unwrap(),
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(
        find_system_by_id(&mut env.connection, system.id)
            .await
            .merging,
        Merging::Merged as i64
    );

    env.run(&["rebuild-roms", "--all", "-m", "SPLIT"])
        .await
        .unwrap();

    let updated_system = find_system_by_id(&mut env.connection, system.id).await;
    assert_eq!(updated_system.merging, Merging::Split as i64);

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let parent = games.iter().find(|g| g.name == "parent").unwrap();
    let clone_sub = games.iter().find(|g| g.name == "clone_sub").unwrap();
    let clone_shared = games.iter().find(|g| g.name == "clone_shared").unwrap();

    let parent_roms = find_roms_by_game_id_no_parents(&mut env.connection, parent.id).await;
    let clone_sub_roms = find_roms_by_game_id_no_parents(&mut env.connection, clone_sub.id).await;
    let clone_shared_roms =
        find_roms_by_game_id_no_parents(&mut env.connection, clone_shared.id).await;

    let parent_rf_id = parent_roms[0].romfile_id.unwrap();
    let clone_sub_rf_id = clone_sub_roms[0].romfile_id.unwrap();
    let clone_shared_rf_id = clone_shared_roms[0].romfile_id.unwrap();

    assert_ne!(
        clone_sub_rf_id, parent_rf_id,
        "clone_sub ROMs must move into their own split ZIP"
    );
    assert_ne!(
        clone_shared_rf_id, parent_rf_id,
        "clone_shared ROMs must move into their own split ZIP"
    );
    let clone_sub_rf = find_romfile_by_id(&mut env.connection, clone_sub_rf_id).await;
    let clone_shared_rf = find_romfile_by_id(&mut env.connection, clone_shared_rf_id).await;
    assert!(clone_sub_rf.path.ends_with("clone_sub.zip"));
    assert!(clone_shared_rf.path.ends_with("clone_shared.zip"));
}
