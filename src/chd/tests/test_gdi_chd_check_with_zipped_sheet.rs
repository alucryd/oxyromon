use super::*;
use crate::database::{
    create_romfile, find_games_by_system_id, find_roms_by_game_id_no_parents, update_rom_romfile,
};
use crate::test_support::{SyntheticGdiSpec, TestEnv};
use tokio::fs;

#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Test Dreamcast Zip Check",
        &[SyntheticGdiSpec {
            game_name: "Zip Game (USA)",
            data_ext: "iso",
            data_sector_size: 2048,
            seed: 55,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    fs::create_dir_all(&system_directory).await.unwrap();
    let game = &find_games_by_system_id(&mut env.connection, system.id).await[0];
    let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
    let gdi_rom = roms.iter().find(|rom| rom.name == "disc.gdi").unwrap();

    let game_fixture = &set.games[0];
    let stored_zip_path = system_directory.join("Zip Game (USA).zip");
    fs::copy(&game_fixture.zip_path, &stored_zip_path)
        .await
        .unwrap();
    let zip_rel_path = stored_zip_path
        .strip_prefix(&env.rom_directory)
        .unwrap()
        .to_str()
        .unwrap();
    let zip_size = stored_zip_path.metadata().unwrap().len();
    let zip_romfile_id = create_romfile(
        &mut env.connection,
        zip_rel_path,
        zip_size,
        RomfileType::Romfile,
        None,
    )
    .await
    .unwrap();
    update_rom_romfile(&mut env.connection, gdi_rom.id, Some(zip_romfile_id)).await;

    let gdi = load_gdi(&game_fixture.folder, "disc.gdi");
    let chd = gdi
        .to_chd_named(
            &env.progress_bar,
            &env.tmp_directory,
            "Zip Game (USA)",
            &[],
            &None,
            None,
        )
        .await
        .unwrap()
        .romfile
        .as_chd()
        .await
        .unwrap();

    let track_names = ["track01.iso", "track02.raw", "track03.iso"];
    let track_roms: Vec<&Rom> = track_names
        .iter()
        .map(|name| roms.iter().find(|rom| rom.name == *name).unwrap())
        .collect();

    // with the sheet still in its ZIP, the tracks are checked in the order given
    chd.check(&mut env.connection, &env.progress_bar, &None, &track_roms)
        .await
        .unwrap();

    // so in reverse order they fail, no sheet on disk putting them back in order
    let reversed_roms: Vec<&Rom> = track_roms.iter().copied().rev().collect();
    assert!(
        chd.check(
            &mut env.connection,
            &env.progress_bar,
            &None,
            &reversed_roms
        )
        .await
        .is_err()
    );

    // and two tracks of three fail
    assert!(
        chd.check(
            &mut env.connection,
            &env.progress_bar,
            &None,
            &track_roms[..2],
        )
        .await
        .is_err()
    );
}
