use super::merged_fixture::*;
use super::*;
use crate::test_support::TestEnv;

/// A member named with `\`, such as `clone_sub\prog.rom`, is not in a clone's
/// folder: `--in-place` reads its name whole, as `check-roms` does, so the
/// clone's ROM is left unlinked and the ZIP passes `check-roms`.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let dat_path = write_merged_arcade_dat(&env.tmp_directory, "FBNeo Backslash");
    env.run(&["import-dats", "--arcade", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;

    let parent_zip = env.rom_directory.join("parent.zip");
    write_zstd_zip(
        &parent_zip,
        &[
            ("shared.rom", SHARED_ROM),
            ("prog.rom", PARENT_PROG_ROM),
            ("clone_sub\\prog.rom", CLONE_SUB_PROG_ROM),
            ("clone_only.rom", CLONE_ONLY_ROM),
            ("extra.rom", CLONE_SHARED_EXTRA_ROM),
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

    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let clone_sub = games.iter().find(|g| g.name == "clone_sub").unwrap();
    let clone_sub_prog = find_roms_by_game_id_no_parents(&mut env.connection, clone_sub.id)
        .await
        .into_iter()
        .find(|rom| rom.name == "prog.rom")
        .unwrap();
    assert!(
        clone_sub_prog.romfile_id.is_none(),
        "a member named with a backslash must not be linked to a clone"
    );

    env.run(&["check-roms", "-s", &system.name]).await.unwrap();
    assert!(parent_zip.is_file(), "check-roms must keep the adopted ZIP");
}
