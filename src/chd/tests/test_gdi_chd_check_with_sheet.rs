use super::*;
use crate::database::update_rom_romfile;
use crate::database::{create_romfile, find_games_by_system_id};

/// A GDI game of data tracks of `data_ext`, its sheet alone in the library.
/// Returns its ROMs, by name, and the folder its set is in.
async fn game_with_sheet(
    env: &mut TestEnv,
    data_ext: &str,
    data_sector_size: u16,
) -> (Vec<Rom>, PathBuf) {
    let set = env.create_synthetic_gdi_set(
        "Test Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Game",
            data_ext,
            data_sector_size,
            seed: 33,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let game = &find_games_by_system_id(&mut env.connection, system.id).await[0];
    let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;

    let sheet_path = env.system_directory(&system).await.join("disc.gdi");
    std::fs::create_dir_all(sheet_path.parent().unwrap()).unwrap();
    std::fs::write(&sheet_path, &set.games[0].gdi_content).unwrap();
    let stored_path = env.stored_path(&sheet_path);
    let romfile_id = create_romfile(
        &mut env.connection,
        &stored_path,
        sheet_path.metadata().unwrap().len(),
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();
    let gdi_rom = roms.iter().find(|rom| rom.name == "disc.gdi").unwrap();
    update_rom_romfile(&mut env.connection, gdi_rom.id, Some(romfile_id)).await;
    (roms, set.games[0].folder.clone())
}

#[tokio::test]
async fn test() {
    for (data_ext, data_sector_size) in [("bin", 2352), ("iso", 2048)] {
        // given
        let mut env = TestEnv::new().await;
        let (roms, folder) = game_with_sheet(&mut env, data_ext, data_sector_size).await;
        let chd = gdi_chd(&env, &folder).await;
        let mut track_roms: Vec<&Rom> = roms.iter().filter(|rom| rom.name != "disc.gdi").collect();
        track_roms.reverse();

        // when, then the sheet puts the tracks given in reverse back in order
        chd.check(&mut env.connection, &env.progress_bar, &None, &track_roms)
            .await
            .unwrap_or_else(|error| panic!("{data_ext}: {error:#}"));

        // a track short fails
        let error = chd
            .check(
                &mut env.connection,
                &env.progress_bar,
                &None,
                &track_roms[..2],
            )
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("expected 2, got 3"),
            "{error:#}"
        );

        // and so does a CHD of the same tracks in another order
        let (first, last) = (
            folder.join(format!("track01.{data_ext}")),
            folder.join(format!("track03.{data_ext}")),
        );
        let swapped = folder.join("swapped");
        std::fs::rename(&first, &swapped).unwrap();
        std::fs::rename(&last, &first).unwrap();
        std::fs::rename(&swapped, &last).unwrap();
        let chd = gdi_chd(&env, &folder).await;
        let error = chd
            .check(&mut env.connection, &env.progress_bar, &None, &track_roms)
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("mismatch"), "{error:#}");
        std::fs::rename(&first, &swapped).unwrap();
        std::fs::rename(&last, &first).unwrap();
        std::fs::rename(&swapped, &last).unwrap();

        // or of an altered track
        env.corrupt(&folder.join(format!("track01.{data_ext}")))
            .await;
        let chd = gdi_chd(&env, &folder).await;
        let error = chd
            .check(&mut env.connection, &env.progress_bar, &None, &track_roms)
            .await
            .unwrap_err();
        assert!(format!("{error:#}").contains("mismatch"), "{error:#}");
    }
}
