use super::strip_header_support::{make_header, make_rule};
use super::*;
use crate::test_support::{RecordingTerm, dir_entry_names};

/// Each file is checked, and a set with a damaged one is skipped.
#[tokio::test]
async fn test() {
    // given
    let (mut env, set) = gdi_sets("ORIGINAL").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    env.corrupt(&directory.join("Game A/track03.bin")).await;
    let games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    let (roms_by_game_id, games_by_id, romfiles_by_id) =
        load_rom_data(&mut env.connection, games, false).await;
    let destination = new_destination(&env, "export");
    let (progress_bar, term) = RecordingTerm::progress_bar();

    // when
    to_original(
        &mut env.connection,
        &progress_bar,
        &destination,
        &system,
        games_by_id,
        roms_by_game_id,
        romfiles_by_id,
        Some((&make_header(16), &[make_rule(0, "4E4553")])),
        None,
    )
    .await
    .unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains("Failed to export \"Game A\": CRC mismatch"),
        "{output}"
    );
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from(["Game B".to_owned()])
    );
    assert_gdi_folder_without(&destination.join("Game B"), &set.games[1], &[]);
}
