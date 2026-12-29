use crate::test_support::{DAT, TestEnv};

/// A name matching no system is an error in every command that takes some,
/// even beside one that matches.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::with_dat(DAT).await;
    let directory = env.tmp_directory.to_str().unwrap().to_owned();

    for args in [
        &["sort-roms", "-y"][..],
        &["check-roms"],
        &["convert-roms", "-a", "-f", "ZIP"],
        &["export-roms", "-f", "ZIP", "-d", &directory],
        &["purge-games"],
        &["purge-systems"],
    ] {
        // when
        let args = [args, &["-s", "Test System", "-s", "Unknown System"]].concat();
        let error = env.run(&args).await.unwrap_err();

        // then
        assert_eq!(
            error.to_string(),
            "No matching system found for \"Unknown System\". `oxyromon info` lists their names",
            "{args:?}"
        );
    }
    env.system().await;
}
