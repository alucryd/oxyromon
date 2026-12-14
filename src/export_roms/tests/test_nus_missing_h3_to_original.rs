use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat("Test System (20261025) (CDN Missing H3).dat").await;

    let update_directory = env.fixture("Test Game (USA) (Update)").await;
    // the H3 file the DAT leaves out stays behind
    let h3 = std::fs::read(update_directory.join("00000012.h3")).unwrap();
    env.run(&["import-roms", update_directory.to_str().unwrap()])
        .await
        .unwrap();

    let system = env.system().await;
    let games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    let (roms_by_game_id, games_by_id, romfiles_by_id) =
        load_rom_data(&mut env.connection, games, false).await;

    let destination_directory = env.tmp_directory.join("destination");
    create_directory(&env.progress_bar, &destination_directory, true)
        .await
        .unwrap();

    // when
    to_original(
        &mut env.connection,
        &env.progress_bar,
        &destination_directory,
        &system,
        games_by_id,
        roms_by_game_id,
        romfiles_by_id,
        None,
        None,
    )
    .await
    .unwrap();

    // then the H3 file the DAT leaves out is rebuilt beside its content
    let game_directory = destination_directory.join("Test Game (USA) (Update)");
    assert_eq!(
        std::fs::read(game_directory.join("00000012.h3")).unwrap(),
        h3
    );
    for name in [
        "00000010",
        "00000011",
        "00000012",
        "00000012.h3",
        "cetk.48",
        "tmd.48",
    ] {
        assert!(game_directory.join(name).is_file(), "{name}");
    }
}
