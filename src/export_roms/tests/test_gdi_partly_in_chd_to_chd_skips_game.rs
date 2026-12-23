use crate::test_support::{RecordingTerm, TestEnv, dir_entry_names};
use std::collections::HashSet;

#[tokio::test]
async fn test() {
    // given a GDI game with a track in a CHD of its own, and a disc after it
    let mut env = TestEnv::with_gdi_game_partly_in_chd_and_disc().await;
    let destination = env.tmp_directory.join("export");
    std::fs::create_dir(&destination).unwrap();
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&[
        "export-roms",
        "-s",
        "%",
        "-f",
        "CHD",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the GDI game alone is skipped
    let output = term.contents();
    assert!(
        output.contains("GDI sets are not exported to CHD, skipping"),
        "{output}"
    );
    assert_eq!(
        dir_entry_names(&destination),
        HashSet::from(["z disc.chd".to_owned()])
    );
}
