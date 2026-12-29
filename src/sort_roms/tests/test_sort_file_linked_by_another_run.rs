use super::*;

/// Another run links a ROM to a file it has just added, after this one has read the
/// files and before it reads the ROMs.
#[tokio::test]
async fn test() {
    // given
    let (mut env, _) = library(&[("Alpha", "alpha", "1.rom")]).await;
    let system = env.system().await;
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    let files_read_before = HashMap::new();

    // when
    let result = sort_game(
        &mut env.connection,
        &system,
        &games[0],
        &files_read_before,
        &HashSet::new(),
        None,
        &mut SharedFiles::default(),
        &None,
    )
    .await;

    // then
    let error = result.err().unwrap().to_string();
    assert_eq!(error, "Another run has changed the files of \"Alpha\"");
}
