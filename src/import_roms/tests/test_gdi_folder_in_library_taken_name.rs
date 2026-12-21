use super::*;
use crate::test_support::{TestEnv, synthetic_bytes};

#[tokio::test]
async fn test() {
    // given a GDI set in its folder in the library, a bad track beside the good one, which
    // bears another name
    let mut env = TestEnv::new().await;
    let (folder, game_directory) = gdi_set_in_library(&mut env).await;
    let bad_track = game_directory.join("track02.raw");
    let good_track = game_directory.join("track02 (1).raw");
    std::fs::rename(&bad_track, &good_track).unwrap();
    let bad_dump = synthetic_bytes(16 * 2352, 5, 2);
    std::fs::write(&bad_track, &bad_dump).unwrap();
    let library = env.rom_directory.to_str().unwrap().to_owned();

    // when
    env.run(&["import-roms", "-u", "skip", &library])
        .await
        .unwrap();

    // then both stay, and the rest of the set is imported
    assert!(std::fs::read(&bad_track).unwrap() == bad_dump);
    assert!(good_track.is_file());
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 4);

    // when the bad one is removed and the library imported again
    std::fs::remove_file(&bad_track).unwrap();
    env.run(&["import-roms", "-u", "skip", &library])
        .await
        .unwrap();

    // then the good one completes the game under its own name
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 5);
    assert_eq!(file_names(&game_directory), file_names(&folder));
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, 2);
}
