use super::*;
use crate::test_support::{RecordingTerm, TestEnv};
use std::time::Duration;

/// A row that another run gives its file's new place while the purge waits for
/// it is kept.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;
    let romfile = env.single_romfile().await;
    let old = env.romfile_path(&romfile);
    let moved = format!("{}.moved", romfile.path);
    std::fs::rename(&old, env.rom_directory.join(&moved)).unwrap();
    let mut other = other_connection(&mut env).await;
    let mut transaction = begin_immediate_transaction(&mut other).await;
    update_romfile(&mut transaction, romfile.id, &moved, 1, romfile.system_id)
        .await
        .unwrap();

    let (progress_bar, term) = RecordingTerm::progress_bar();
    let sort = async {
        while !term.contents().contains("Processing missing") {
            tokio::task::yield_now().await;
        }
        // for the purge to have listed the row, and wait for the lock
        tokio::time::sleep(Duration::from_millis(300)).await;
        commit_transaction(transaction).await;
    };
    let mut purge = Purge::new(true, None);
    let (result, ()) = tokio::join!(
        purge_missing_romfiles(&mut env.connection, &progress_bar, &mut purge),
        sort
    );

    result.unwrap();
    assert_eq!(env.single_romfile().await.path, moved);
}
