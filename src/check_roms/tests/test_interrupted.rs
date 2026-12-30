use super::*;
use crate::test_support::RecordingTerm;
use futures::executor::block_on;
use sqlx::Connection;
use std::sync::mpsc;

/// A check that stops halfway, killed or cancelled by an MCP client, leaves the
/// files it moved where the database says they are: each move is committed
/// before the next file is read.
#[tokio::test]
async fn test() {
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
