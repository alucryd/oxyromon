use super::*;
use crate::test_support::TestEnv;

const GAME_A_DISK1: &[u8] = b"Test Game (Europe) first disk\n";
const GAME_B_DISK1: &[u8] = b"Another Test Game (Europe) first disk\n";

#[tokio::test]
async fn test() {
    // given two games whose archives hold a ROM of the same name, as
    // computer disks do with a plain `disk1.dsk`
    let mut env = TestEnv::with_dat("Test System (20261204) (Colliding Names).dat").await;
    let game_a = env.fixture("Test Game (Europe) (Colliding).zip").await;
    let game_b = env
        .fixture("Another Test Game (Europe) (Colliding).zip")
        .await;
    env.import_roms(&[&game_a, &game_b]).await;
    let system = env.system().await;

    let games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games.len(), 2);
    let (roms_by_game_id, games_by_id, romfiles_by_id) =
        load_rom_data(&mut env.connection, games, false).await;

    let destination_directory = env.tmp_directory.join("destination");
    create_directory(&env.progress_bar, &destination_directory, true)
        .await
        .unwrap();

    // when both games are exported
    let error = to_original(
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
    .unwrap_err();

    // then the export bails, naming the shared path
    let error = error.to_string();
    assert!(error.contains("would both be exported to"), "{error}");
    assert!(error.contains("disk1.dsk"), "{error}");
    // and the ROM under it is one game's whole disk, not the other's
    let disk1 = std::fs::read(destination_directory.join("disk1.dsk")).unwrap();
    assert!(
        disk1 == GAME_A_DISK1 || disk1 == GAME_B_DISK1,
        "\"disk1.dsk\" holds neither game's disk: {disk1:?}"
    );
}
