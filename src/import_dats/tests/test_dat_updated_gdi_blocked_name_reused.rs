use super::*;

/// Updates a library of a GDI set and a game of another format with a DAT listing `games`, by
/// name, seed and whether each is a GDI set: the other game takes the set's name, and the set a
/// name where a file the database does not know has its track 1's place. Checks that both games'
/// first files stay where they are.
async fn assert_both_left(set_first: bool) {
    // given
    let (set, other, new_other) = (gdi_set(1), other_game(2), other_game(3));
    let (mut env, system_directory) = library(&[("Game", &set), ("Other", &other)], &[]).await;
    let other_file = synthetic_bytes(600, 4, 1);
    let taken_path = system_directory.join("Game (GDI)").join("track01.bin");
    std::fs::create_dir(taken_path.parent().unwrap()).unwrap();
    std::fs::write(&taken_path, &other_file).unwrap();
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
    let track01 = files
        .insert(
            "Game (GDI)/track01.bin".to_owned(),
            rom_hashes(&other_file).3,
        )
        .unwrap();
    let other_track01 = files
        .insert("Game/track01.bin".to_owned(), track01)
        .unwrap();
    files.insert("Other/track01.bin".to_owned(), other_track01);
    assert_eq!(files_on_disk(&system_directory), files);
    files.retain(|path, _| !path.ends_with("track01.bin"));
    assert_eq!(files_in_database(&mut env).await, files);
    assert_eq!(env.romfiles().await.len(), files.len());
    for game_name in ["Game", "Game (GDI)"] {
        assert_eq!(
            completions(&mut env).await[game_name],
            Completion::Partial as i64
        );
    }
    assert_taken_places(
        &output,
        &system_directory,
        &[
            ("Game/track01.bin", "Game (GDI)/track01.bin"),
            ("Other/track01.bin", "Game/track01.bin"),
        ],
    );
}

#[tokio::test]
async fn test_after_the_set() {
    assert_both_left(true).await;
}

#[tokio::test]
async fn test_before_the_set() {
    assert_both_left(false).await;
}
