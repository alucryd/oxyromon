use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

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

#[tokio::test]
async fn test_force_clears_all_links_on_zero_match_and_skips_stub() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Force Edge");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_dir = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    std::fs::create_dir_all(&system_dir).unwrap();

    let parent_zip = system_dir.join("parent.zip");
    let bios_zip = system_dir.join("bios.zip");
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
        system_dir.to_str().unwrap(),
    ])
    .await
    .unwrap();

    set_bool(
        &mut env.connection,
        "ARCADE_CLONE_STUBS",
        true,
        Some(system.id),
    )
    .await;
    env.run(&["sort-roms", "--all", "-y"]).await.unwrap();
    let stub_path = system_dir.join("clone_sub.zip");
    assert!(stub_path.is_file());

    write_zstd_zip(&parent_zip, &[("garbage.bin", b"not any known rom")]);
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
    let parent = games.iter().find(|g| g.name == "parent").unwrap();
    assert_eq!(parent.completion, Completion::None as i64);
    for rom in find_roms_by_game_id_no_parents(&mut env.connection, parent.id).await {
        assert!(
            rom.romfile_id.is_none(),
            "stale link on {} must be cleared when replaced ZIP has 0 valid ROMs",
            rom.name
        );
    }
    assert!(
        find_romfile_by_file(&mut env.connection, Some(system.id), &parent_zip)
            .await
            .unwrap()
            .is_none(),
        "orphaned romfiles row must be removed after zero-match --force"
    );

    // Restoring a valid parent.zip and running --in-place WITHOUT --force must succeed.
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
        parent_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    let games_restored = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(
        games_restored
            .iter()
            .find(|g| g.name == "parent")
            .unwrap()
            .completion,
        Completion::Full as i64
    );

    write_zstd_zip(
        &stub_path,
        &[
            ("prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
        ],
    );
    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        "--force",
        stub_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let stub_row = find_romfile_by_file(&mut env.connection, Some(system.id), &stub_path)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stub_row.romfile_type, RomfileType::Stub as i64);
    assert!(
        find_roms_by_romfile_id(&mut env.connection, stub_row.id)
            .await
            .is_empty(),
        "ROMs must never be linked to a RomfileType::Stub row"
    );
}
