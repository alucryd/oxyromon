use super::*;

const TRACK_1: &str = "Game (Track 1).bin";
const SHEET: &str = "Game.cue";
const GAME: GameRoms<'_> = (
    "Game",
    &[
        (TRACK_1, b"the first track"),
        ("Game (Track 2).bin", b"the second track"),
        (SHEET, b"the cue sheet"),
    ],
);
const FORMATS: [(&str, &str); 2] = [("ZIP", "zip"), ("7Z", "7z")];

/// The first and the last of the game's files by name.
const TRASHED: [&str; 2] = [TRACK_1, SHEET];

#[tokio::test]
async fn test_good_file() {
    for (format, extension) in FORMATS {
        for trashed in TRASHED {
            // given
            let (mut env, system_directory) = loose_games(&[GAME]).await;
            trash_good_file(&mut env, &system_directory.join(trashed)).await;

            // when
            env.run(&["convert-roms", "-a", "-f", format])
                .await
                .unwrap();

            // then
            assert!(dir_entry_names(&system_directory.join("Trash")).is_empty());
            let archive_path = system_directory.join(format!("Game.{extension}"));
            assert_archive_outlives_purge(&mut env, &archive_path, 3).await;
        }
    }
}

#[tokio::test]
async fn test_damaged_file() {
    for (format, extension) in FORMATS {
        for trashed in TRASHED {
            // given
            let (mut env, system_directory) = loose_games(&[GAME]).await;
            let good_copy = env.tmp_directory.join(trashed);
            std::fs::copy(system_directory.join(trashed), &good_copy).unwrap();
            env.corrupt(&system_directory.join(trashed)).await;
            env.run(&["check-roms", "-a"]).await.unwrap();
            let files = snapshot(&system_directory);
            let rows = env.rows().await;

            // when
            let convert = ["convert-roms", "-a", "-f", format];
            env.run(&convert).await.unwrap();

            // then
            assert_eq!(snapshot(&system_directory), files);
            assert_eq!(env.rows().await, rows);

            // when the file is replaced by a good copy
            env.run(&["purge-roms", "-t", "-y"]).await.unwrap();
            env.import_roms(&[&good_copy]).await;
            env.run(&convert).await.unwrap();

            // then the archive holds each file once: check-roms refuses others
            let archive_path = system_directory.join(format!("Game.{extension}"));
            assert_archive_outlives_purge(&mut env, &archive_path, 3).await;
        }
    }
}

#[tokio::test]
async fn test_missing_file() {
    for (format, _) in FORMATS {
        for trashed in TRASHED {
            // given
            let (mut env, system_directory) = loose_games(&[GAME]).await;
            trash_good_file(&mut env, &system_directory.join(trashed)).await;
            std::fs::remove_file(system_directory.join("Trash").join(trashed)).unwrap();
            let files = snapshot(&system_directory);
            let rows = env.rows().await;

            // when
            env.run(&["convert-roms", "-a", "-f", format])
                .await
                .unwrap();

            // then
            assert_eq!(snapshot(&system_directory), files);
            assert_eq!(env.rows().await, rows);
        }
    }
}

#[tokio::test]
async fn test_damaged_file_unchecked() {
    for (format, extension) in FORMATS {
        for trashed in TRASHED {
            // given
            let (mut env, system_directory) = loose_games(&[GAME]).await;
            env.corrupt(&system_directory.join(trashed)).await;
            env.run(&["check-roms", "-a"]).await.unwrap();

            // when
            env.run(&["convert-roms", "-a", "-f", format, "--no-check"])
                .await
                .unwrap();
            env.run(&["purge-roms", "-t", "-y"]).await.unwrap();

            // then the good files are still there
            let archive_path = system_directory.join(format!("Game.{extension}"));
            let archive = CommonRomfile::from_path(&archive_path).unwrap();
            let entries = archive.as_archive(&env.progress_bar, None).await.unwrap();
            assert_eq!(entries.len(), 3);
        }
    }
}
