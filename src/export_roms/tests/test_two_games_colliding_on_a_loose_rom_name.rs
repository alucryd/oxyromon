use super::*;
use crate::test_support::TestEnv;

const GAME_A_DISK1: &[u8] = b"Test Game (Europe) first disk\n";
const GAME_B_DISK1: &[u8] = b"Another Test Game (Europe) first disk\n";

#[tokio::test]
async fn test() {
    // given two games whose loose ROMs share a name, which the library
    // keeps apart in a folder per game
    let mut env = TestEnv::with_dat("Test System (20261204) (Colliding Names).dat").await;
    set_string(&mut env.connection, "GAME_SUBFOLDERS", "always", None).await;
    let source_a = env.tmp_directory.join("source-a");
    let source_b = env.tmp_directory.join("source-b");
    create_directory(&env.progress_bar, &source_a, true)
        .await
        .unwrap();
    create_directory(&env.progress_bar, &source_b, true)
        .await
        .unwrap();
    std::fs::write(source_a.join("disk1.dsk"), GAME_A_DISK1).unwrap();
    std::fs::write(
        source_a.join("Test Game (Europe) (Disk 2).dsk"),
        b"Test Game (Europe) second disk\n",
    )
    .unwrap();
    std::fs::write(source_b.join("disk1.dsk"), GAME_B_DISK1).unwrap();
    std::fs::write(
        source_b.join("Another Test Game (Europe) (Disk 2).dsk"),
        b"Another Test Game (Europe) second disk\n",
    )
    .unwrap();
    env.import_roms(&[
        &source_a.join("disk1.dsk"),
        &source_a.join("Test Game (Europe) (Disk 2).dsk"),
        &source_b.join("disk1.dsk"),
        &source_b.join("Another Test Game (Europe) (Disk 2).dsk"),
    ])
    .await;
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
    // and the file under it is one game's whole disk, not the other's
    let disk1 = std::fs::read(destination_directory.join("disk1.dsk")).unwrap();
    assert!(
        disk1 == GAME_A_DISK1 || disk1 == GAME_B_DISK1,
        "\"disk1.dsk\" holds neither game's disk: {disk1:?}"
    );
}
