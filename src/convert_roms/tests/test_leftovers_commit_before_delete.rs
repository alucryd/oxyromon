use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a transaction holding a write, and leftovers of a file then of a
    // directory, which remove_file refuses for any user, root included
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let file = env.tmp_directory.join("source.rom");
    tokio::fs::write(&file, b"source").await.unwrap();
    let directory = env.tmp_directory.join("undeletable");
    tokio::fs::create_dir(&directory).await.unwrap();

    let mut transaction = begin_transaction(&mut env.connection).await;
    set_string(
        &mut transaction,
        "GAME_SUBFOLDERS",
        "always",
        Some(system.id),
    )
    .await;
    let leftovers = Leftovers {
        files: vec![
            CommonRomfile::from_path(&file).unwrap(),
            CommonRomfile::from_path(&directory).unwrap(),
        ],
        ..Default::default()
    };

    // when committing then deleting, the second deletion fails
    let result = leftovers
        .commit_then_delete(transaction, &env.progress_bar)
        .await;
    assert!(result.is_err());

    // then the write was committed before any deletion (#471), and the
    // deletions ran in order up to the failure
    assert_eq!(
        get_string(&mut env.connection, "GAME_SUBFOLDERS", Some(system.id)).await,
        Some("always".to_string())
    );
    assert!(!file.exists());
    assert!(directory.is_dir());
}
