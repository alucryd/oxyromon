use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// An incomplete merged set adopts as Partial, a re-run without `--force` leaves
/// it so, and `--force` on a replaced ZIP links the ROMs it now holds and clears
/// the links to those it no longer does.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Incomplete");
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
            ("extra.rom", CLONE_SHARED_EXTRA_ROM),
            ("readme.txt", b"extra unmatched documentation"),
        ],
    );
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);
    let initial_bytes = std::fs::read(&parent_zip).unwrap();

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

    assert_eq!(std::fs::read(&parent_zip).unwrap(), initial_bytes);

    let game_completion =
        |games: &[Game], name: &str| games.iter().find(|g| g.name == name).unwrap().completion;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(game_completion(&games, "parent"), Completion::Full as i64);
    assert_eq!(game_completion(&games, "bios"), Completion::Full as i64);
    assert_eq!(
        game_completion(&games, "clone_sub"),
        Completion::Partial as i64
    );
    assert_eq!(
        game_completion(&games, "clone_shared"),
        Completion::Partial as i64
    );
    assert_eq!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .len(),
        2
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
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(
        game_completion(&games, "clone_sub"),
        Completion::Partial as i64
    );
    assert_eq!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .len(),
        2
    );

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

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(game_completion(&games, "parent"), Completion::Full as i64);
    assert_eq!(
        game_completion(&games, "clone_sub"),
        Completion::Full as i64
    );
    assert_eq!(
        game_completion(&games, "clone_shared"),
        Completion::Full as i64
    );
    assert_eq!(
        find_romfiles_by_system_id(&mut env.connection, system.id)
            .await
            .len(),
        2
    );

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
        "--force",
        parent_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(
        game_completion(&games, "clone_sub"),
        Completion::Full as i64
    );
    assert_eq!(
        game_completion(&games, "clone_shared"),
        Completion::Partial as i64
    );
    let clone_shared = games.iter().find(|g| g.name == "clone_shared").unwrap();
    let clone_shared_roms =
        find_roms_by_game_id_no_parents(&mut env.connection, clone_shared.id).await;
    let extra_rom = clone_shared_roms
        .iter()
        .find(|r| r.name == "extra.rom")
        .unwrap();
    assert!(
        extra_rom.romfile_id.is_none(),
        "stale romfile_id on missing extra.rom must be cleared on --force"
    );
}
