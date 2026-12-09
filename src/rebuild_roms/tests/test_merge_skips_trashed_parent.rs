use super::*;
use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::TestEnv;

/// A parent's ZIP in the trash, where `check-roms` moves one that fails its
/// check with its ROMs still linked to it, is not where `rebuild-roms` merges
/// the clones.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Trashed Parent");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
        &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
    );
    let clone_zip = env.rom_directory.join("clone_sub.zip");
    write_zstd_zip(
        &clone_zip,
        &[
            ("prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
        ],
    );
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);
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

    // moved to the trash as check-roms moves a ZIP that fails its check
    let romfile = find_romfile_by_file(&mut env.connection, Some(system.id), &parent_zip)
        .await
        .unwrap()
        .unwrap();
    let trashed_zip = get_trash_path(&mut env.connection, Some(&system), &parent_zip)
        .await
        .unwrap();
    romfile
        .as_common(&mut env.connection)
        .await
        .unwrap()
        .rename(&env.progress_bar, &trashed_zip, false)
        .await
        .unwrap()
        .update(&mut env.connection, &env.progress_bar, romfile.id)
        .await
        .unwrap();
    let trash_directory = get_trash_directory(&mut env.connection, Some(&system))
        .await
        .unwrap();
    assert!(trashed_zip.starts_with(&trash_directory));

    env.run(&["rebuild-roms", "--all", "-m", "MERGED"])
        .await
        .unwrap();

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let clone_sub = games.iter().find(|game| game.name == "clone_sub").unwrap();
    for rom in find_roms_by_game_id_no_parents(&mut env.connection, clone_sub.id).await {
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        let path = romfile.as_common(&mut env.connection).await.unwrap().path;
        assert!(
            !path.starts_with(&trash_directory),
            "{} was merged into the trash",
            rom.name
        );
    }
}
