use super::*;

/// Renames a GDI set and gives its name to a game of another format, whose first file is named
/// as the set's, the update listing that name before or after the other game's old one, and
/// checks that every file has its new place.
async fn assert_all_renamed(set_first: bool) {
    // given
    let (set, other, new_other) = (gdi_set(1), other_game(2), other_game(3));
    let (mut env, system_directory) = library(&[("Game", &set), ("Other", &other)], &[]).await;
    let mut games = vec![
        ("Game", &other),
        ("Other", &new_other),
        ("Game (GDI)", &set),
    ];
    if !set_first {
        games.swap(0, 1);
    }
    let dat_path = write_dat(&env, "20260202", &games);

    // when
    let output = update_dat(&mut env, &dat_path).await;

    // then
    let mut files = files_in("Game (GDI)", &set);
    files.extend(files_in("Game", &other));
    assert_eq!(files_on_disk(&system_directory), files);
    assert_eq!(files_in_database(&mut env).await, files);
    for game_name in ["Game", "Game (GDI)"] {
        assert_eq!(
            completions(&mut env).await[game_name],
            Completion::Full as i64
        );
    }
    assert_taken_places(&output, &system_directory, &[]);
}

#[tokio::test]
async fn test_after_the_set() {
    assert_all_renamed(true).await;
}

#[tokio::test]
async fn test_before_the_set() {
    assert_all_renamed(false).await;
}
