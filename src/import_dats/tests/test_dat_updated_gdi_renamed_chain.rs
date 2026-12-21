use super::*;

/// Updates three GDI sets with a DAT listing `games`, which gives the first the second's name,
/// the second the third's and the third a new one, and checks that every file has its new place.
async fn assert_all_renamed(games: &[(&str, u8)]) {
    // given
    let (mut env, system_directory) =
        gdi_library(&[("Game 1", 11), ("Game 2", 22), ("Game 3", 33)]).await;
    let (dat_path, new_games) = write_gdi_dat(&env, "20260202", games);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then
    let files: BTreeMap<String, String> = games
        .iter()
        .zip(&new_games)
        .flat_map(|((game_name, _), game)| gdi_files(game_name, game))
        .collect();
    assert_eq!(files_on_disk(&system_directory), files);
    assert_eq!(files_in_database(&mut env).await, files);
    assert_eq!(env.romfiles().await.len(), files.len());
    for (game_name, _) in games {
        assert_eq!(
            completions(&mut env).await[*game_name],
            Completion::Full as i64
        );
    }
    assert!(!system_directory.join("Game 1").exists());
    assert_taken_places(&output, &system_directory, &[]);
}

#[tokio::test]
async fn test_each_before_the_one_in_its_place() {
    assert_all_renamed(&[("Game 2", 11), ("Game 3", 22), ("Game 4", 33)]).await;
}

#[tokio::test]
async fn test_each_after_the_one_in_its_place() {
    assert_all_renamed(&[("Game 4", 33), ("Game 3", 22), ("Game 2", 11)]).await;
}
