use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI set imported from a dump with a bad track
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks()[..1]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let game_directory = env.system_directory(&system).await.join("Game A");
    let folder = &set.games[0].folder;
    let bad_dump = gdi_dump(&env, folder, "bad", Some("track03.bin"));
    env.run(&["import-roms", "-u", "skip", bad_dump.to_str().unwrap()])
        .await
        .unwrap();
    assert_eq!(
        file_names(&game_directory),
        ["IP.BIN", "disc.gdi", "track01.bin", "track02.raw"]
    );
    assert_eq!(file_names(&bad_dump), ["track03.bin"]);

    // when importing a good dump, deleting what is invalid or already there
    let good_dump = gdi_dump(&env, folder, "good", None);
    env.run(&[
        "import-roms",
        "-d",
        "-u",
        "skip",
        good_dump.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the missing track joins its game, and the files it already had stay in the folder
    let track = game_directory.join("track03.bin");
    assert_eq!(
        std::fs::read(&track).unwrap(),
        std::fs::read(folder.join("track03.bin")).unwrap()
    );
    let stored = env.stored_path(&track);
    assert!(
        env.romfiles()
            .await
            .iter()
            .any(|romfile| romfile.path == stored)
    );
    let full_games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(full_games.len(), 1);
    assert_eq!(full_games[0].completion, 2);
    assert_eq!(
        file_names(&good_dump),
        ["IP.BIN", "disc.gdi", "track01.bin", "track02.raw"]
    );
}
