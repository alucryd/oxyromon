use super::strip_header_support::*;
use crate::test_support::{RecordingTerm, TestEnv};

#[tokio::test]
async fn test() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let romfile_path = env.fixture(UNHEADERED_FIXTURE).await;
    env.import_roms(&[romfile_path.as_path()]).await;
    let system = env.system().await;

    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir_all(&destination).unwrap();
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ORIGINAL",
        "--strip-header",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    assert_eq!(std::fs::read_dir(&destination).unwrap().count(), 0);
    assert!(
        term.contents().contains("has no header defined, skipping"),
        "{}",
        term.contents()
    );
}
