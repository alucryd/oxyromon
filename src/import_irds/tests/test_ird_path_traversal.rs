use super::*;
use crate::test_support::TestEnv;
use ::test_support::ps3;

#[tokio::test]
async fn test() {
    // given a game whose IRD holds a crafted directory record climbing out
    // of the JB folder, which its file listing reads back as `PS3_GAME/..`
    let mut env = TestEnv::with_dat("Test System (20240704) (IRD).dat").await;
    let game = find_games(&mut env.connection).await.remove(0);
    let parent_roms = find_roms_by_game_id_no_parents(&mut env.connection, game.id).await;
    let disc = ps3::traversal_disc();
    let roms_before = find_roms(&mut env.connection).await.len();

    // when the crafted IRD is imported
    let ird = ird_rs::Ird::parse(&disc.ird).unwrap();
    let result = import_ird(
        &mut env.connection,
        &env.progress_bar,
        &game,
        &ird,
        &disc.ird,
        parent_roms.first(),
    )
    .await;

    // then the import is refused, naming the offender
    let err = format!("{:#}", result.unwrap_err());
    assert!(err.contains("PS3_GAME/.."), "{err}");

    // and nothing is persisted, the transaction being rolled back
    let roms = find_roms(&mut env.connection).await;
    assert_eq!(roms.len(), roms_before);
    assert!(!roms.iter().any(|rom| rom.name.contains("..")));
}
