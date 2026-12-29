use super::*;
use crate::test_support::{RecordingTerm, TestEnv};

/// What is owned comes first, apart from what the DAT lists, then each system
/// and its directory, and the format libraries last.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    env.import_roms(&[&path]).await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();

    main(&mut env.connection, &progress_bar).await.unwrap();

    let output = term.contents();
    let owned = output.find("Owned:     1 complete").expect(&output);
    let catalog = output.find("Catalog:").expect(&output);
    let line = format!("Test System: 1 of {} games complete", system.games_total);
    let of_system = output.find(&line).expect(&output);
    let dependencies = output.find("Dependencies").expect(&output);
    assert!(owned < catalog && catalog < of_system && of_system < dependencies);
    assert!(output.contains(&directory.display().to_string()));
}
