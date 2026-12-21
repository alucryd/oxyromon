use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a CUE/BIN CHD of a game that sort-roms would trash, games nested in subfolders
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    env.set_string("GAME_SUBFOLDERS", "always", system.id).await;
    let game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|game| game.name == "Test Game (USA, Europe) (CUE BIN)")
        .unwrap();
    game.update_sorting(&mut env.connection, Sorting::Ignored)
        .await;

    // when
    env.import_roms(&[&romfile_path]).await;

    // then it lands under its game's name in the system directory, sorting left to sort-roms
    let romfile = env.single_romfile().await;
    assert_eq!(
        romfile.path,
        env.stored_path(&system_directory.join("Test Game (USA, Europe) (CUE BIN).chd"))
    );
    assert!(env.romfile_path(&romfile).is_file());
}
