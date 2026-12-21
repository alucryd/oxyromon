use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv};

fn spec<'a>(
    game_name: &'a str,
    data_ext: &'a str,
    data_sector_size: u16,
    seed: u8,
) -> SyntheticGdiSpec<'a> {
    SyntheticGdiSpec {
        game_name,
        data_ext,
        data_sector_size,
        seed,
        ..Default::default()
    }
}

#[tokio::test]
async fn test() {
    // given a staging folder holding one game's loose GDI files beside
    // another game's GDI folder and a third game's archive
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[
            spec("Game A", "bin", 2352, 11),
            spec("Game B", "iso", 2048, 22),
            spec("Game C", "bin", 2048, 33),
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();

    let mixed = env.tmp_directory.join("mixed");
    std::fs::create_dir(&mixed).unwrap();
    for name in set.games[0].file_hashes.keys() {
        std::fs::rename(set.games[0].folder.join(name), mixed.join(name)).unwrap();
    }
    let game_b_folder = mixed.join("Game B");
    std::fs::rename(&set.games[1].folder, &game_b_folder).unwrap();
    let game_c_zip = mixed.join("Game C.zip");
    std::fs::rename(&set.games[2].zip_path, &game_c_zip).unwrap();

    let system = env.system().await;

    // when
    env.run(&["import-roms", "-u", "skip", mixed.to_str().unwrap()])
        .await
        .unwrap();

    // then the folder and the archive beside the loose files are imported too
    let full_games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    let full_names: Vec<&str> = full_games.iter().map(|game| game.name.as_str()).collect();
    assert_eq!(full_names, vec!["Game A", "Game B", "Game C"]);
    assert!(!game_b_folder.exists());
    assert!(!game_c_zip.exists());
    assert_eq!(env.romfiles().await.len(), 9);
}
