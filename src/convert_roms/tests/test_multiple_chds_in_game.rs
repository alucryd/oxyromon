use crate::test_support::{RecordingTerm, TestEnv, snapshot};

/// A game holding two CHDs, one an ISO, is skipped rather than stopping the run.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let system = env.import_iso_and_chd_game().await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let system_directory = env.system_directory(&system).await;
    let before = snapshot(&system_directory);
    assert_eq!(before.len(), 2, "{before:?}");

    for args in [
        &["convert-roms", "-f", "CHD", "-r", "-a"][..],
        &["convert-roms", "-f", "ORIGINAL", "-a"],
        &["convert-roms", "-f", "ZIP", "-a"],
    ] {
        // when
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;
        env.run(args).await.unwrap();

        // then
        let output = term.contents();
        assert!(output.contains("Multiple CHDs found"), "{args:?}: {output}");
        assert_eq!(snapshot(&system_directory), before, "{args:?}");
    }
}
