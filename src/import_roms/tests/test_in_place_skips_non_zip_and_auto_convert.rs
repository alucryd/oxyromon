use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// A directory walk adopts only lowercase `.zip` files that are ZIPs, outside
/// any `Trash` directory, and leaves them as they are even when
/// `PREFER_FORMAT` is `ORIGINAL`, which would otherwise extract them.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo AutoConvert");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let bak_zip = env.rom_directory.join("parent.bak");
    write_zstd_zip(
        &bak_zip,
        &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
    );
    let fake_zip = env.rom_directory.join("clone_sub.zip");
    std::fs::write(&fake_zip, b"not actually a zip archive").unwrap();
    let upper_zip = env.rom_directory.join("clone_shared.ZIP");
    write_zstd_zip(&upper_zip, &[("extra.rom", CLONE_SHARED_EXTRA_ROM)]);
    let trashed_zip = env.rom_directory.join("Trash").join("parent.zip");
    write_zstd_zip(
        &trashed_zip,
        &[("shared.rom", SHARED_ROM), ("prog.rom", PARENT_PROG_ROM)],
    );
    let parent_zip = env.rom_directory.join("parent.zip");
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
    let bios_zip = env.rom_directory.join("bios.zip");
    write_zstd_zip(&bios_zip, &[("bios.rom", BIOS_ROM)]);
    let parent_bytes_before = std::fs::read(&parent_zip).unwrap();
    let bios_bytes_before = std::fs::read(&bios_zip).unwrap();

    env.set_string("PREFER_FORMAT", "ORIGINAL", system.id).await;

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

    assert_eq!(std::fs::read(&parent_zip).unwrap(), parent_bytes_before);
    assert_eq!(std::fs::read(&bios_zip).unwrap(), bios_bytes_before);

    let mut paths: Vec<String> = find_romfiles_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .map(|rf| rf.path)
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        vec!["bios.zip".to_string(), "parent.zip".to_string()],
        "only lowercase valid ZIPs should be adopted and preserved without auto-conversion"
    );

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    for game in &games {
        assert_eq!(
            game.completion,
            Completion::Full as i64,
            "game {} must remain Full with its ZIP untouched",
            game.name
        );
    }
}
