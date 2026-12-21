use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI set imported from a dump with a bad track, the good one then put in its
    // folder in the library
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks()[..1]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let folder = &set.games[0].folder;
    let dump = gdi_dump(&env, folder, "bad", Some("track03.bin"));
    env.run(&["import-roms", "-u", "skip", dump.to_str().unwrap()])
        .await
        .unwrap();
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 4);
    let system = env.system().await;
    let game_directory = env.system_directory(&system).await.join("Game A");
    std::fs::copy(
        folder.join("track03.bin"),
        game_directory.join("track03.bin"),
    )
    .unwrap();

    // when the library is imported, deleting what is invalid or already there
    let library = env.rom_directory.to_str().unwrap().to_owned();
    env.run(&["import-roms", "-d", "-u", "skip", &library])
        .await
        .unwrap();

    // then the track joins its game, whose other files stay
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 5);
    assert_eq!(file_names(&game_directory), file_names(folder));
    let full_games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(full_games[0].completion, 2);
}
