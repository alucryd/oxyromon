use super::*;

/// Another connection keeps the write lock for longer than a purge waits: the
/// purge fails, and the file and its row stay.
#[tokio::test]
async fn test() {
    // given an orphan and a foreign file
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let path = env.fixture("Test Game (Asia).rom").await;
    env.import_roms(&[&path]).await;
    let system = env.system().await;
    for rom in env.roms_with_romfiles(&system).await {
        update_rom_romfile(&mut env.connection, rom.id, None).await;
    }
    let orphan = env.single_romfile().await;
    let foreign = env.rom_directory.join("foreign.rom");
    std::fs::write(&foreign, b"1").unwrap();
    sqlx::query("PRAGMA busy_timeout = 0")
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let mut other = other_connection(&mut env).await;
    let _transaction = begin_immediate_transaction(&mut other).await;

    // when
    let results = [
        env.run(&["purge-roms", "-o", "-y"]).await,
        env.run(&["purge-roms", "-f", "-y"]).await,
    ];

    // then
    for result in results {
        let error = result.unwrap_err();
        assert!(format!("{error:#}").contains("locked"), "{error:#}");
    }
    let romfile = env.single_romfile().await;
    assert_eq!(romfile.id, orphan.id);
    assert!(env.romfile_path(&romfile).is_file());
    assert!(foreign.is_file());
}
