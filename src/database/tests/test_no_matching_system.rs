use super::*;
use crate::test_support::TestEnv;

const PREFIX: &str = "No matching system found for";

#[tokio::test]
async fn test_no_systems() {
    let mut env = TestEnv::new().await;
    assert_eq!(
        no_matching_system(&mut env.connection, "Test")
            .await
            .to_string(),
        format!("{PREFIX} \"Test\". There are no systems yet, import a DAT first")
    );
}

/// A part of a name and a misspelt one get the systems they may be, in the
/// order of their names, and one that is like none gets none.
#[tokio::test]
async fn test_close_names() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    env.import_dats(&["Language Test System (20200721).dat"])
        .await;
    for (name, expected) in [
        (
            "test sys",
            "Close names: \"Language Test System\", \"Test System\". Give a whole name, or % for any part of it",
        ),
        (
            "Tset System",
            "Close names: \"Test System\". Give a whole name, or % for any part of it",
        ),
        ("Commodore", "`oxyromon info` lists their names"),
        ("%", "`oxyromon info` lists their names"),
    ] {
        assert_eq!(
            no_matching_system(&mut env.connection, name)
                .await
                .to_string(),
            format!("{PREFIX} \"{name}\". {expected}")
        );
    }
}

/// The only close name is listed, not acted on.
#[tokio::test]
async fn test_close_name_is_not_selected() {
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let path = env.fixture("Test Game (USA, Europe).rom").await;
    let result = env
        .run(&[
            "import-roms",
            "--system",
            "Test Sys",
            path.to_str().unwrap(),
        ])
        .await;
    let error = result.unwrap_err().to_string();
    assert!(error.contains("Close names: \"Test System\""), "{error}");
    assert!(path.is_file());
    assert!(find_romfiles(&mut env.connection).await.is_empty());
}
