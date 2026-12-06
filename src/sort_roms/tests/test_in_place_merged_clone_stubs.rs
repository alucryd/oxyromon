use super::*;
use crate::import_roms::tests::merged_fixture::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Stubs");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = get_system_directory(&mut env.connection, &system)
        .await
        .unwrap();
    std::fs::create_dir_all(&system_directory).unwrap();

    // parent.zip holds parent + clone_sub (complete), but omits clone_shared's extra.rom (incomplete)
    let parent_zip = system_directory.join("parent.zip");
    let bios_zip = system_directory.join("bios.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("clone_sub/prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
        ],
    );
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);
    let parent_bytes_before = std::fs::read(&parent_zip).unwrap();

    env.run(&[
        "import-roms",
        "--system",
        &system.name,
        "--in-place",
        system_directory.to_str().unwrap(),
    ])
    .await
    .unwrap();

    let updated_system = find_system_by_id(&mut env.connection, system.id).await;
    assert_eq!(updated_system.merging, Merging::Merged as i64);

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let completion = |name: &str| games.iter().find(|g| g.name == name).unwrap().completion;
    assert_eq!(completion("parent"), Completion::Full as i64);
    assert_eq!(completion("bios"), Completion::Full as i64);
    assert_eq!(completion("clone_sub"), Completion::Full as i64);
    assert_eq!(completion("clone_shared"), Completion::Partial as i64);
    assert!(
        find_romfiles_owned_by_system_id(&mut env.connection, system.id)
            .await
            .iter()
            .all(|rf| rf.romfile_type != RomfileType::Stub as i64)
    );

    set_bool(
        &mut env.connection,
        "ARCADE_CLONE_STUBS",
        true,
        Some(system.id),
    )
    .await;
    env.run(&["sort-roms", "--all", "-y"]).await.unwrap();

    let complete_stub = system_directory.join("clone_sub.zip");
    let incomplete_stub = system_directory.join("clone_shared.zip");
    assert!(complete_stub.is_file());
    assert_eq!(std::fs::read(&complete_stub).unwrap(), EMPTY_ZIP);
    assert_eq!(std::fs::metadata(&complete_stub).unwrap().len(), 22);
    assert!(!incomplete_stub.exists());

    let stub_rows: Vec<Romfile> = find_romfiles_owned_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .filter(|rf| rf.romfile_type == RomfileType::Stub as i64)
        .collect();
    assert_eq!(stub_rows.len(), 1);
    assert!(stub_rows[0].path.ends_with("clone_sub.zip"));

    let games_after = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(
        games_after
            .iter()
            .find(|g| g.name == "clone_shared")
            .unwrap()
            .completion,
        Completion::Partial as i64
    );

    assert_eq!(std::fs::read(&parent_zip).unwrap(), parent_bytes_before);
}
