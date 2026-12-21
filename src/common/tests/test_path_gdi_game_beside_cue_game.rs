use super::*;
use crate::test_support::{TestEnv, logiqx_dat};

#[tokio::test]
async fn test() {
    // given a GDI game and a CUE game, each with a track01.bin, and games in no folder
    let mut env = TestEnv::new().await;
    let dat = logiqx_dat(
        "Test Dreamcast",
        &[
            (
                "Gdi Game (USA)",
                &[
                    ("Gdi Game (USA).gdi", b"gdi".as_slice()),
                    ("track01.bin", b"gdi track".as_slice()),
                ],
            ),
            (
                "Cue Game (USA)",
                &[
                    ("Cue Game (USA).cue", b"cue".as_slice()),
                    ("track01.bin", b"cue track".as_slice()),
                ],
            ),
        ],
    );
    let dat_path = env.tmp_directory.join("Test Dreamcast.dat");
    std::fs::write(&dat_path, dat).unwrap();
    env.run(&["import-dats", dat_path.to_str().unwrap()])
        .await
        .unwrap();
    set_string(&mut env.connection, "GAME_SUBFOLDERS", "never", None).await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;

    // when / then only the GDI game's track nests in a folder of its own
    for (game_name, expected) in [
        ("Gdi Game (USA)", "Gdi Game (USA)/track01.bin"),
        ("Cue Game (USA)", "track01.bin"),
    ] {
        let game = games.iter().find(|game| game.name == game_name).unwrap();
        let roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
        let rom = roms.iter().find(|rom| rom.name == "track01.bin").unwrap();
        let romfile = Romfile {
            id: 1,
            path: rom.name.clone(),
            size: 0,
            parent_id: None,
            romfile_type: RomfileType::Romfile as i64,
            system_id: None,
        };
        let path = romfile
            .as_common(&mut env.connection)
            .await
            .unwrap()
            .get_sorted_path(&mut env.connection, &system, game, rom, &None, &None)
            .await
            .unwrap();
        assert_eq!(
            path.strip_prefix(&system_directory).unwrap(),
            Path::new(expected),
            "game={game_name}"
        );
    }
}
