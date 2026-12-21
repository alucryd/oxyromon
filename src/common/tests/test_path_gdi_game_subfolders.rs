use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Test Dreamcast",
        &[
            SyntheticGdiSpec {
                game_name: "Alpha (USA)",
                data_ext: "iso",
                data_sector_size: 2048,
                companion_name: Some("IP.BIN"),
                seed: 1,
                ..Default::default()
            },
            SyntheticGdiSpec {
                game_name: "Beta (USA) (Disc 1)",
                data_ext: "iso",
                data_sector_size: 2048,
                companion_name: Some("IP.BIN"),
                seed: 2,
                shared_audio_seed: Some(9),
                shared_companion_seed: Some(10),
                ..Default::default()
            },
            SyntheticGdiSpec {
                game_name: "Beta (USA) (Disc 2)",
                data_ext: "iso",
                data_sector_size: 2048,
                companion_name: Some("IP.BIN"),
                seed: 3,
                shared_audio_seed: Some(9),
                shared_companion_seed: Some(10),
                reverse_dat_order: true,
                ..Default::default()
            },
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;

    let cases = [
        (
            "never",
            vec![
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Alpha (USA).chd",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(ZIP_EXTENSION),
                    "Alpha (USA).zip",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(SEVENZIP_EXTENSION),
                    "Alpha (USA).7z",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(ORE_EXTENSION),
                    "Alpha (USA).ore",
                ),
                ("Alpha (USA)", "disc.gdi", None, "Alpha (USA)/disc.gdi"),
                ("Alpha (USA)", "IP.BIN", None, "Alpha (USA)/IP.BIN"),
                (
                    "Beta (USA) (Disc 1)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Beta (USA) (Disc 1).chd",
                ),
                (
                    "Beta (USA) (Disc 1)",
                    "disc.gdi",
                    None,
                    "Beta (USA) (Disc 1)/disc.gdi",
                ),
                (
                    "Beta (USA) (Disc 1)",
                    "IP.BIN",
                    None,
                    "Beta (USA) (Disc 1)/IP.BIN",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Beta (USA) (Disc 2).chd",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "disc.gdi",
                    None,
                    "Beta (USA) (Disc 2)/disc.gdi",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "IP.BIN",
                    None,
                    "Beta (USA) (Disc 2)/IP.BIN",
                ),
            ],
        ),
        (
            "multiple",
            vec![
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Alpha (USA).chd",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(ZIP_EXTENSION),
                    "Alpha (USA).zip",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(SEVENZIP_EXTENSION),
                    "Alpha (USA).7z",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(ORE_EXTENSION),
                    "Alpha (USA).ore",
                ),
                ("Alpha (USA)", "disc.gdi", None, "Alpha (USA)/disc.gdi"),
                ("Alpha (USA)", "IP.BIN", None, "Alpha (USA)/IP.BIN"),
                (
                    "Beta (USA) (Disc 1)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Beta (USA)/Beta (USA) (Disc 1).chd",
                ),
                (
                    "Beta (USA) (Disc 1)",
                    "disc.gdi",
                    None,
                    "Beta (USA)/Beta (USA) (Disc 1)/disc.gdi",
                ),
                (
                    "Beta (USA) (Disc 1)",
                    "IP.BIN",
                    None,
                    "Beta (USA)/Beta (USA) (Disc 1)/IP.BIN",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Beta (USA)/Beta (USA) (Disc 2).chd",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "disc.gdi",
                    None,
                    "Beta (USA)/Beta (USA) (Disc 2)/disc.gdi",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "IP.BIN",
                    None,
                    "Beta (USA)/Beta (USA) (Disc 2)/IP.BIN",
                ),
            ],
        ),
        (
            "always",
            vec![
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Alpha (USA)/Alpha (USA).chd",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(ZIP_EXTENSION),
                    "Alpha (USA)/Alpha (USA).zip",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(SEVENZIP_EXTENSION),
                    "Alpha (USA)/Alpha (USA).7z",
                ),
                (
                    "Alpha (USA)",
                    "disc.gdi",
                    Some(ORE_EXTENSION),
                    "Alpha (USA)/Alpha (USA).ore",
                ),
                ("Alpha (USA)", "disc.gdi", None, "Alpha (USA)/disc.gdi"),
                ("Alpha (USA)", "IP.BIN", None, "Alpha (USA)/IP.BIN"),
                (
                    "Beta (USA) (Disc 1)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Beta (USA)/Beta (USA) (Disc 1).chd",
                ),
                (
                    "Beta (USA) (Disc 1)",
                    "disc.gdi",
                    None,
                    "Beta (USA)/Beta (USA) (Disc 1)/disc.gdi",
                ),
                (
                    "Beta (USA) (Disc 1)",
                    "IP.BIN",
                    None,
                    "Beta (USA)/Beta (USA) (Disc 1)/IP.BIN",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "disc.gdi",
                    Some(CHD_EXTENSION),
                    "Beta (USA)/Beta (USA) (Disc 2).chd",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "disc.gdi",
                    None,
                    "Beta (USA)/Beta (USA) (Disc 2)/disc.gdi",
                ),
                (
                    "Beta (USA) (Disc 2)",
                    "IP.BIN",
                    None,
                    "Beta (USA)/Beta (USA) (Disc 2)/IP.BIN",
                ),
            ],
        ),
    ];

    // when / then
    for (setting, assertions) in cases {
        set_string(&mut env.connection, "GAME_SUBFOLDERS", setting, None).await;
        for (game_name, rom_name, extension, expected) in assertions {
            let game = games
                .iter()
                .find(|game| game.name == game_name)
                .unwrap_or_else(|| panic!("missing game \"{game_name}\""));
            let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
            let rom = roms
                .iter()
                .find(|rom| rom.name == rom_name)
                .unwrap_or_else(|| panic!("missing rom \"{rom_name}\" in \"{game_name}\""));
            let romfile = Romfile {
                id: 1,
                path: rom_name.to_owned(),
                size: 0,
                parent_id: None,
                romfile_type: RomfileType::Romfile as i64,
                system_id: None,
            };
            let path = romfile
                .as_common(&mut env.connection)
                .await
                .unwrap()
                .get_sorted_path(&mut env.connection, &system, game, rom, &None, &extension)
                .await
                .unwrap();
            let relative = path.strip_prefix(&system_directory).unwrap();
            assert_eq!(
                relative,
                Path::new(expected),
                "GAME_SUBFOLDERS={setting}, game={game_name}, rom={rom_name}, ext={extension:?}"
            );
        }
    }
}
