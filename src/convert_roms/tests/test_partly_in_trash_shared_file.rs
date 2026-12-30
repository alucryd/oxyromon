use super::*;

/// Converts a kept game and one that `sort-roms` ignores, whose files are in `Trash`,
/// the track `shared` that both list included, and checks that the kept one outlives
/// a purge, whether or not the library is `sorted` before it.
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
    for name in [shared, "Beta (Japan).cue"] {
        env.trash(&system_directory.join(name)).await;
    }
    assert!(system_directory.join("Trash").join(shared).is_file());

    // when
    env.run(&["convert-roms", "-a", "-f", format])
        .await
        .unwrap();

    // then the ignored game has the track as well, until the purge
    let extension = format.to_lowercase();
    let beta_name = format!("Beta (Japan).{extension}");
    assert_eq!(
        dir_entry_names(&system_directory.join("Trash")),
        [beta_name].into()
    );
    if sorted {
        env.run(&["sort-roms", "-y", "-a", "-r", "US"])
            .await
            .unwrap();
    }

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
