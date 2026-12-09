use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// `--in-place` needs `--system` naming a single Split or Merged arcade system
/// and conflicts with `--extract`, `--trash` and `--delete`; it skips a ZIP
/// outside `ROM_DIRECTORY`, and one another system owns, even with `--force`.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_a = write_merged_arcade_dat(&env.tmp_directory, "Arcade One");
    let dat_b = write_merged_arcade_dat(&env.tmp_directory, "Arcade Two");
    env.run(&["import-dats", "--arcade", dat_a.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["import-dats", "--arcade", dat_b.to_str().unwrap()])
        .await
        .unwrap();
    env.import_dats(&["Test System (20200721).dat"]).await;

    let systems = find_systems(&mut env.connection).await;
    let arcade_one = systems.iter().find(|s| s.name == "Arcade One").unwrap();
    let arcade_two = systems.iter().find(|s| s.name == "Arcade Two").unwrap();
    let console = systems.iter().find(|s| s.name == "Test System").unwrap();

    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);

    assert!(
        env.run(&["import-roms", "--in-place", bios_zip.to_str().unwrap()])
            .await
            .is_err()
    );

    let err = env
        .run(&[
            "import-roms",
            "--system",
            "Arcade%",
            "--in-place",
            bios_zip.to_str().unwrap(),
        ])
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("single arcade system"),
        "unexpected error: {err:#}"
    );

    for conflicting in ["--extract", "--trash", "--delete"] {
        assert!(
            subcommand()
                .try_get_matches_from(["import-roms", "--in-place", conflicting, "bios.zip"])
                .is_err(),
            "--in-place must conflict with {conflicting}"
        );
    }

    assert!(
        env.run(&[
            "import-roms",
            "--system",
            &console.name,
            "--in-place",
            bios_zip.to_str().unwrap(),
        ])
        .await
        .is_err()
    );

    for unsupported in [
        Merging::NonMerged,
        Merging::FullNonMerged,
        Merging::FullMerged,
    ] {
        update_system_merging(&mut env.connection, arcade_one.id, unsupported).await;
        assert!(
            env.run(&[
                "import-roms",
                "--system",
                &arcade_one.name,
                "--in-place",
                bios_zip.to_str().unwrap(),
            ])
            .await
            .is_err()
        );
    }
    update_system_merging(&mut env.connection, arcade_one.id, Merging::Split).await;

    let outside_zip = env.tmp_directory.join("outside").join("bios.zip");
    write_zstd_zip(&outside_zip, &[("bios.rom", BIOS_ROM)]);
    env.run(&[
        "import-roms",
        "--system",
        &arcade_one.name,
        "--in-place",
        outside_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, arcade_one.id)
            .await
            .is_empty()
    );
    assert!(outside_zip.exists());

    env.run(&[
        "import-roms",
        "--system",
        &arcade_one.name,
        "--in-place",
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert_eq!(
        find_romfiles_by_system_id(&mut env.connection, arcade_one.id)
            .await
            .len(),
        1
    );

    env.run(&[
        "import-roms",
        "--system",
        &arcade_two.name,
        "--in-place",
        "--force",
        bios_zip.to_str().unwrap(),
    ])
    .await
    .unwrap();
    assert!(
        find_romfiles_by_system_id(&mut env.connection, arcade_two.id)
            .await
            .is_empty()
    );
    let owned_by_one = find_romfiles_by_system_id(&mut env.connection, arcade_one.id).await;
    assert_eq!(owned_by_one.len(), 1);
    assert_eq!(owned_by_one[0].system_id, Some(arcade_one.id));
}
