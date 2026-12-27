use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn a_failed_replacement_keeps_both_patches() {
    let mut env = TestEnv::with_dat("Test System (20240908) (Patches).dat").await;
    let input = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&input]).await;
    let system = env.system().await;
    let rom = env.roms_with_romfiles(&system).await[0].id;
    let ips = env.fixture("Test Game (USA, Europe).ips").await;
    let args = [
        "import-patches",
        ips.to_str().unwrap(),
        "--rom",
        &rom.to_string(),
        "--force",
    ];
    env.run(&args).await.unwrap();
    let patch = find_patches_by_rom_id(&mut env.connection, rom).await[0].romfile_id;
    let row = find_romfile_by_id(&mut env.connection, patch).await;
    let stored = env.rom_directory.join(&row.path);
    let original = std::fs::read(&stored).unwrap();
    let files = crate::test_support::dir_entry_names(stored.parent().unwrap());

    // the database refuses the new patch, which would take the same path
    sqlx::query(
        "CREATE TRIGGER refuse BEFORE UPDATE ON romfiles
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .execute(&mut *env.connection)
    .await
    .unwrap();
    std::fs::write(&ips, b"PATCHbroken").unwrap();
    assert!(env.run(&args).await.is_err());

    assert_eq!(std::fs::read(&stored).unwrap(), original);
    assert_eq!(std::fs::read(&ips).unwrap(), b"PATCHbroken");
    let kept = find_romfile_by_id(&mut env.connection, patch).await;
    assert_eq!((kept.path, kept.size), (row.path, row.size));
    // nor is the copy left behind
    assert_eq!(
        crate::test_support::dir_entry_names(stored.parent().unwrap()),
        files
    );
}
