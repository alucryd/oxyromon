use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given two GDI games alike to the last file, which only a folder's name tells apart, both
    // imported from a dump with a bad track, and a third game
    let mut env = TestEnv::new().await;
    let [game_a, mut game_b] = gdi_games_sharing_tracks();
    game_b.seed = game_a.seed;
    let game_c = SyntheticGdiSpec {
        game_name: "Game C",
        data_ext: "iso",
        data_sector_size: 2048,
        seed: 33,
        ..Default::default()
    };
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &[game_a, game_b, game_c]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let track_a = system_directory.join("Game A").join("track03.bin");
    let track_b = system_directory.join("Game B").join("track03.bin");
    let folder = &set.games[0].folder;
    for name in ["Game A", "Game B"] {
        let dump = gdi_dump(&env, folder, name, Some("track03.bin"));
        env.run(&["import-roms", "-u", "skip", dump.to_str().unwrap()])
            .await
            .unwrap();
    }
    assert_eq!(env.romfiles().await.len(), 8);

    // when both lack the track, then neither gets it
    let dump = gdi_dump(&env, folder, "dump", None);
    env.run(&["import-roms", "-u", "first", dump.to_str().unwrap()])
        .await
        .unwrap();
    assert_eq!(env.romfiles().await.len(), 8);
    assert_eq!(file_names(&dump), file_names(folder));

    // when the folder has a game's name, then that game gets it
    let named_dump = gdi_dump(&env, folder, "Game A", None);
    env.run(&["import-roms", "-u", "skip", named_dump.to_str().unwrap()])
        .await
        .unwrap();
    assert!(track_a.is_file());
    assert!(!track_b.exists());

    // when a single game still lacks it, then that game gets it
    env.run(&["import-roms", "-u", "skip", dump.to_str().unwrap()])
        .await
        .unwrap();
    assert!(track_b.is_file());
    assert_eq!(env.romfiles().await.len(), 10);
    assert_eq!(
        file_names(&dump),
        ["IP.BIN", "disc.gdi", "track01.bin", "track02.raw"]
    );

    // when both are complete, then only the folder's other files are imported
    std::fs::copy(
        set.games[2].folder.join("track01.iso"),
        dump.join("other.iso"),
    )
    .unwrap();
    env.run(&["import-roms", "-d", "-u", "skip", dump.to_str().unwrap()])
        .await
        .unwrap();
    assert!(
        system_directory
            .join("Game C")
            .join("track01.iso")
            .is_file()
    );
    assert_eq!(env.romfiles().await.len(), 11);
    assert_eq!(
        file_names(&dump),
        ["IP.BIN", "disc.gdi", "track01.bin", "track02.raw"]
    );
}
