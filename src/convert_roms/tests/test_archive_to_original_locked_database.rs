use super::*;

/// Another connection keeps the write lock for longer than a write waits: the
/// conversion fails, the archive stays, and the next run converts the game.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat(DAT).await;
    let archive_path = env.fixture("Test Game (USA, Europe) (Full).7z").await;
    env.import_roms(&[&archive_path]).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let archive_path = system_directory.join("Test Game (USA, Europe) (CUE BIN).7z");
    let paths = [".cue", " (Track 01).bin", " (Track 02).bin"]
        .map(|end| system_directory.join(format!("Test Game (USA, Europe) (CUE BIN){end}")));
    let rows = env.rows().await;
    sqlx::query("PRAGMA busy_timeout = 0")
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let mut other = other_connection(&mut env).await;
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut other)
        .await
        .unwrap();
    let args = ["convert-roms", "-f", "ORIGINAL", "-a"];

    // when
    let error = env.run(&args).await.unwrap_err();

    // then
    assert!(format!("{error:#}").contains("locked"), "{error:#}");
    assert!(archive_path.is_file());
    assert_eq!(env.rows().await, rows);
    for path in &paths {
        assert!(!path.exists(), "{}", path.display());
    }

    // when
    sqlx::query("ROLLBACK").execute(&mut other).await.unwrap();
    env.run(&args).await.unwrap();

    // then
    assert!(!archive_path.exists());
    for path in &paths {
        assert!(path.is_file(), "{}", path.display());
    }
}
