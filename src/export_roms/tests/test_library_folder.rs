use super::library_folder_support::*;

/// The library has a file of the name exported, but for CSO.
#[tokio::test]
async fn test() {
    for format in ["ORIGINAL", "ISO", "CSO"] {
        // given
        let (mut env, library_path) = with_two_systems().await;

        assert_refused(&mut env, format, library_path.parent().unwrap()).await;
    }
}
