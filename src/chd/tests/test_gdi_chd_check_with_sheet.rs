use super::*;
use crate::database::{
    create_romfile, find_games_by_system_id, find_roms_by_game_id_no_parents, update_rom_romfile,
};
use crate::test_support::{SyntheticGdiSpec, TestEnv};
use tokio::fs;

#[tokio::test]
async fn test() {
    for (data_ext, data_sector_size, seed) in [("bin", 2352, 33), ("iso", 2048, 44)] {
        let mut env = TestEnv::new().await;
        let system_label = format!("Test Dreamcast Check {data_ext}");
        let set = env.create_synthetic_gdi_set(
            &system_label,
            &[SyntheticGdiSpec {
                game_name: "Check Game (USA)",
                data_ext,
                data_sector_size,
                seed,
                reverse_dat_order: true,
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
        let stored_gdi_path = system_directory.join("disc.gdi");
        fs::copy(game_fixture.folder.join("disc.gdi"), &stored_gdi_path)
            .await
            .unwrap();
        let gdi_rel_path = stored_gdi_path
            .strip_prefix(&env.rom_directory)
            .unwrap()
            .to_str()
            .unwrap();
        let gdi_size = stored_gdi_path.metadata().unwrap().len();
        let gdi_romfile_id = create_romfile(
            &mut env.connection,
            gdi_rel_path,
            gdi_size,
            RomfileType::Romfile,
            None,
        )
        .await
        .unwrap();
        update_rom_romfile(&mut env.connection, gdi_rom.id, Some(gdi_romfile_id)).await;

        let gdi = load_gdi(&game_fixture.folder, "disc.gdi");
        let chd = gdi
            .to_chd_named(
                &env.progress_bar,
                &env.tmp_directory,
                "Check Game (USA)",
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

        let track_names = [
            format!("track01.{data_ext}"),
            "track02.raw".to_owned(),
            format!("track03.{data_ext}"),
        ];
        let reversed_roms: Vec<&Rom> = track_names
            .iter()
            .rev()
            .map(|name| roms.iter().find(|rom| rom.name == *name).unwrap())
            .collect();

        // tracks given in reverse order pass, the sheet on disk putting them back in order
        chd.check(
            &mut env.connection,
            &env.progress_bar,
            &None,
            &reversed_roms,
        )
        .await
        .unwrap_or_else(|err| panic!("expected check to pass for {data_ext}: {err:#}"));

        // a CHD of a track 1 with one byte flipped fails
        let corrupt_folder = env.tmp_directory.join(format!("corrupt-{data_ext}"));
        fs::create_dir(&corrupt_folder).await.unwrap();
        for name in std::iter::once("disc.gdi").chain(track_names.iter().map(String::as_str)) {
            let mut bytes = fs::read(game_fixture.folder.join(name)).await.unwrap();
            if name == track_names[0] {
                bytes[0] ^= 0xff;
            }
            fs::write(corrupt_folder.join(name), &bytes).await.unwrap();
        }
        let corrupt_gdi = load_gdi(&corrupt_folder, "disc.gdi");
        let corrupt_chd = corrupt_gdi
            .to_chd_named(
                &env.progress_bar,
                &env.tmp_directory,
                &format!("Corrupt {data_ext}"),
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
        assert!(
            corrupt_chd
                .check(
                    &mut env.connection,
                    &env.progress_bar,
                    &None,
                    &reversed_roms
                )
                .await
                .is_err(),
            "expected track byte mismatch to fail check for {data_ext}"
        );

        // two tracks of three fail
        assert!(
            chd.check(
                &mut env.connection,
                &env.progress_bar,
                &None,
                &reversed_roms[..2],
            )
            .await
            .is_err(),
            "expected fewer tracks to fail check for {data_ext}"
        );

        // four tracks of three fail
        let mut extra_track = find_roms_by_game_id_no_parents(&mut env.connection, game.id)
            .await
            .remove(0);
        extra_track.name = format!("track04.{data_ext}");
        let with_extra = [
            reversed_roms[0],
            reversed_roms[1],
            reversed_roms[2],
            &extra_track,
        ];
        assert!(
            chd.check(&mut env.connection, &env.progress_bar, &None, &with_extra)
                .await
                .is_err(),
            "expected extra track to fail check for {data_ext}"
        );
    }
}
