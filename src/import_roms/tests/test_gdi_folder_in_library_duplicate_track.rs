use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two GDI games sharing their audio track, the first in the library, a copy of that
    // track in its folder
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks());
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let folder = set.games[0].folder.to_str().unwrap();
    env.run(&["import-roms", "-u", "skip", folder])
        .await
        .unwrap();
    let before = romfiles_on_disk(&mut env).await;
    assert_eq!(before.len(), 5);
    let system = env.system().await;
    let game_directory = env.system_directory(&system).await.join("Game A");
    let copy = game_directory.join("track02 copy.raw");
    std::fs::copy(game_directory.join("track02.raw"), &copy).unwrap();

    // when the library is imported, deleting what is invalid or already there
    let library = env.rom_directory.to_str().unwrap().to_owned();
    env.run(&["import-roms", "-d", "-u", "skip", &library])
        .await
        .unwrap();

    // then the copy stays, rather than going to the second game
    assert_eq!(romfiles_on_disk(&mut env).await, before);
    assert!(copy.is_file());
}
