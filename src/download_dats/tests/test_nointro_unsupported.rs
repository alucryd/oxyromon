use super::*;
use crate::test_support::TestEnv;

/// Asking for a No-Intro download fails before any request, naming the update
/// check and the manual import.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;

    for arguments in [
        &["download-dats", "--nointro"][..],
        &["download-dats", "--nointro", "--all"],
        &["download-dats", "--nointro", "--update", "--force"],
        &["download-dats", "--nointro", "--update", "--save", "dats"],
    ] {
        let matches = subcommand().get_matches_from(arguments);

        // when
        let error = main(&mut env.connection, &matches, &env.progress_bar)
            .await
            .unwrap_err()
            .to_string();

        // then
        assert!(
            error.contains("download-dats --nointro --update"),
            "{error}"
        );
        assert!(error.contains("import-dats"), "{error}");
    }
}
