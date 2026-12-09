use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// `--force` on a ZIP that no longer holds any of its game's ROMs clears every
/// link and deletes its row, and a clone stub written by `sort-roms` never has
/// ROMs linked to it.
#[tokio::test]
async fn test() {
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
