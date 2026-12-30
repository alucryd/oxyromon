use super::*;
use crate::test_support::snapshot;

#[tokio::test]
async fn test_damaged_file() {
    // given a damaged file beside a good one
    let mut env = library(&["Bad", "Good"]).await;
    let bad = path_of(&mut env, "Bad").await;
    env.corrupt(&bad).await;
    let files = snapshot(&env.rom_directory);
    let rows = env.rows().await;

    // when only reporting, then it is named and nothing changed
    let report = checked(&mut env, &["--report-only"]).await;
    assert_eq!(report.message(), "1 passed, 1 failed. Nothing was changed");
    assert!(report.findings[0].path.ends_with("Bad.rom"));
    assert_eq!(report.findings[0].status, Status::Failed);
    assert_eq!(snapshot(&env.rom_directory), files);
    assert_eq!(env.rows().await, rows);

    // and a check that isn't moves it
    let report = checked(&mut env, &[]).await;
    assert_eq!(report.message(), "1 passed, 1 failed, 1 moved to Trash");
    assert!(!bad.exists());
}

#[tokio::test]
async fn test_damaged_store() {
    // given a store with a damaged block its parity covers
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).gb.7z").await;
    env.import_roms(&[&romfile_path]).await;
    let system = env.system().await;
    env.set_bool("ORE_STORE", true, system.id).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let store = system_store(&mut env.connection, &system).await.unwrap();
    let segment = store.join("segment-000001.ores");
    let mut bytes = std::fs::read(&segment).unwrap();
    let sound = bytes.clone();
    bytes[100] ^= 0x40;
    std::fs::write(&segment, &bytes).unwrap();
    let files = snapshot(&env.rom_directory);
    let rows = env.rows().await;

    // when only reporting, then the store is left damaged
    let report = checked(&mut env, &["--report-only"]).await;
    let stores: Vec<Status> = report
        .findings
        .iter()
        .filter(|finding| finding.path == store.display().to_string())
        .map(|finding| finding.status)
        .collect();
    assert_eq!(stores, [Status::Failed]);
    assert_eq!(snapshot(&env.rom_directory), files);
    assert_eq!(env.rows().await, rows);

    // and the store check of one that isn't repairs it
    let mut report = Report::default();
    check_system_store(&env.progress_bar, &store, &mut report).await;
    assert_eq!(report.findings[0].status, Status::Repaired);
    assert_eq!(std::fs::read(&segment).unwrap(), sound);
}
