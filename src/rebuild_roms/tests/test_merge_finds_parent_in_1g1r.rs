use super::*;
use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::TestEnv;

/// A set `sort-roms` filed under `1G1R` is merged where it is: `rebuild-roms`
/// finds the parent's ZIP there through its ROMs' links rather than starting
/// another in the system directory.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Sorted");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    std::fs::create_dir_all(&system_directory).unwrap();
    write_zstd_zip(
        &system_directory.join("parent.zip"),
        &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
    );
    write_zstd_zip(
        &system_directory.join("clone_sub.zip"),
        &[
            ("prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
        ],
    );
    write_zstd_zip(
        &system_directory.join("bios.zip"),
        &[("bios.rom", BIOS_ROM)],
    );
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        system_directory.to_str().unwrap(),
    ])
    .await
    .unwrap();

    for set_type in ["bios", "parent", "clone"] {
        env.add_to_list("REGIONS_ONE_ARCADE", set_type, system.id)
            .await;
    }
    env.run(&["sort-roms", "--all", "-y"]).await.unwrap();
    let one_region_directory = get_one_region_directory(&mut env.connection, &system)
        .await
        .unwrap();
    let parent_zip = one_region_directory.join("parent.zip");
    assert!(parent_zip.is_file());

    env.run(&["rebuild-roms", "--all", "-m", "MERGED"])
        .await
        .unwrap();

    let paths: Vec<String> = find_romfiles_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .map(|romfile| romfile.path)
        .collect();
    assert!(
        !system_directory.join("parent.zip").exists(),
        "a second parent.zip was started in the system directory: {paths:?}"
    );
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let clone_sub = games.iter().find(|game| game.name == "clone_sub").unwrap();
    for rom in find_roms_by_game_id_no_parents(&mut env.connection, clone_sub.id).await {
        let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
        let path = romfile.as_common(&mut env.connection).await.unwrap().path;
        assert_eq!(
            path, parent_zip,
            "{} not merged into the 1G1R ZIP",
            rom.name
        );
    }
}
