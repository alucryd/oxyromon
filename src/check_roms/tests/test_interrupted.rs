use super::*;
use crate::model::Completion;
use crate::test_support::{RecordingTerm, chd_sha1};
use futures::executor::block_on;
use sqlx::Connection;
use std::sync::mpsc;

/// A check that stops halfway, killed or cancelled by an MCP client, leaves the
/// files it moved where the database says they are: each move is committed
/// before the next file is read.
#[tokio::test]
async fn test_moved() {
    // given two damaged files
    let mut env = library(&["Bad 1", "Bad 2"]).await;
    for name in ["Bad 1", "Bad 2"] {
        let path = path_of(&mut env, name).await;
        env.corrupt(&path).await;
    }
    let database: String = sqlx::query_scalar("SELECT file FROM pragma_database_list")
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    let mut other = SqliteConnection::connect(&database).await.unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when another connection looks as the second is reached
    let (sender, seen) = mpsc::channel();
    let rom_directory = env.rom_directory.clone();
    term.on_text("Processing \"Bad 2.rom\"", move || {
        let paths: Vec<String> = block_on(
            sqlx::query_scalar("SELECT path FROM romfiles ORDER BY id").fetch_all(&mut other),
        )
        .unwrap();
        let complete: i64 = block_on(
            sqlx::query_scalar("SELECT COUNT(*) FROM games WHERE completion = 2")
                .fetch_one(&mut other),
        )
        .unwrap();
        let there = paths.iter().all(|path| rom_directory.join(path).is_file());
        sender.send((paths, there, complete)).unwrap();
    });
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then every row has its file, the first's in Trash
    let (paths, there, complete) = seen.recv().unwrap();
    assert!(there, "{paths:?}");
    assert!(paths[0].contains("/Trash/"), "{paths:?}");
    assert!(!paths[1].contains("/Trash/"), "{paths:?}");
    // and its game no longer looks complete
    assert_eq!(complete, 1);
}

/// A disk its CHD does not hold is let go of along with its game's completion:
/// no stop leaves a game complete without its disk.
#[tokio::test]
async fn test_unlinked() {
    // given a CHD linked to an image and to a disk it no longer holds
    let game = "Test Game (USA, Europe) (ISO)";
    let (mut env, _) =
        import_chd_as_image_and_disk(game, "AAA disk", "Test Game (USA, Europe) (ISO).chd").await;
    let other_sha1 =
        chd_sha1(&env.fixture_source("Test Game (USA, Europe) (Single Track).chd")).await;
    import_image_and_disk_dat(&mut env, "20200722", game, "AAA disk", &other_sha1).await;
    let database: String = sqlx::query_scalar("SELECT file FROM pragma_database_list")
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    let mut other = SqliteConnection::connect(&database).await.unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when another connection looks between the file and the completion
    let (sender, seen) = mpsc::channel();
    term.on_text("All 1 files passed", move || {
        let state: (i64, i64) = block_on(
            sqlx::query_as(
                "SELECT (SELECT COUNT(*) FROM roms WHERE romfile_id IS NOT NULL),
                        (SELECT MAX(completion) FROM games)",
            )
            .fetch_one(&mut other),
        )
        .unwrap();
        sender.send(state).unwrap();
    });
    env.run(&["check-roms", "-a"]).await.unwrap();

    // then the disk was still linked, as its game was still complete
    assert_eq!(seen.recv().unwrap(), (2, Completion::Full as i64));
    // and both have changed once it is done
    let (completion, linked) = completion_and_linked_roms(&mut env, game).await;
    assert_eq!(completion, Completion::Partial as i64);
    assert_eq!(linked.len(), 1);
}
