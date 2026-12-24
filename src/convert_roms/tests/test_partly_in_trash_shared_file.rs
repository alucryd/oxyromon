use super::*;

/// Converts a kept game and one that `sort-roms` ignores, which took the track
/// `shared` that both list to `Trash`, and checks that the kept one outlives a
/// purge, whether or not the library is `sorted` again first.
async fn assert_kept_game_whole(format: &str, shared: &str, sorted: bool) {
    // given
    let (mut env, system_directory) = loose_games(&[
        (
            "Alpha (USA)",
            &[
                (shared, b"the shared track"),
                ("Alpha (USA).cue", b"alpha's sheet"),
            ],
        ),
        (
            "Beta (Japan)",
            &[
                (shared, b"the shared track"),
                ("Beta (Japan).cue", b"beta's sheet"),
            ],
        ),
    ])
    .await;
    let sort = ["sort-roms", "-y", "-a", "-r", "US"];
    env.run(&sort).await.unwrap();
    let trashed_path = system_directory.join("Trash").join(shared);
    assert!(trashed_path.is_file());

    // when, stopping on the ignored game, which is left without the track
    let error = env
        .run(&["convert-roms", "-a", "-f", format])
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains(trashed_path.to_str().unwrap()),
        "{error:#}"
    );
    if sorted {
        env.run(&sort).await.unwrap();
    }

    // then
    let extension = format.to_lowercase();
    let archive_path = system_directory.join(format!("Alpha (USA).{extension}"));
    assert_archive_outlives_purge(&mut env, &archive_path, 2).await;
}

#[tokio::test]
async fn test_first_by_name() {
    for format in ["ZIP", "7Z"] {
        for sorted in [false, true] {
            assert_kept_game_whole(format, "01.bin", sorted).await;
        }
    }
}

#[tokio::test]
async fn test_last_by_name() {
    for format in ["ZIP", "7Z"] {
        for sorted in [false, true] {
            assert_kept_game_whole(format, "Track.bin", sorted).await;
        }
    }
}
