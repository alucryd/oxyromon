use super::*;
use crate::database::{find_games_by_system_id, find_roms_by_game_id_no_parents};
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a CHD of two tracks, both of them its game's
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let game = find_games_by_system_id(&mut env.connection, system.id)
        .await
        .into_iter()
        .find(|game| game.name == "Test Game (USA, Europe) (CUE BIN)")
        .unwrap();
    let mut roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
    roms.retain(|rom| rom.name.ends_with(".bin"));
    roms.sort_by(|a, b| a.name.cmp(&b.name));
    let chd_path = env
        .fixture("Test Game (USA, Europe) (Multiple Tracks).chd")
        .await;
    let chd = CommonRomfile::from_path(&chd_path)
        .unwrap()
        .as_chd()
        .await
        .unwrap();
    let roms: Vec<&Rom> = roms.iter().collect();
    chd.check(&mut env.connection, &env.progress_bar, &None, &roms)
        .await
        .unwrap();

    // when only the first is checked against it
    let result = chd
        .check(&mut env.connection, &env.progress_bar, &None, &roms[..1])
        .await;

    // then it fails, as the second track has no ROM
    let error = result.unwrap_err();
    assert!(
        format!("{error:#}").contains("expected 1, got 2"),
        "{error:#}"
    );
}
