use super::*;
use crate::test_support::TestEnv;

/// A directory that is not there, or a file, is refused by name, and the
/// setting stays as it was.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let missing = env.tmp_directory.join("missing");
    let file = env.tmp_directory.join("file");
    std::fs::write(&file, "").unwrap();

    for path in [missing, file] {
        let path = path.to_str().unwrap();

        // when
        let error = env
            .run(&["config", "--set", "ROM_DIRECTORY", path])
            .await
            .unwrap_err()
            .to_string();

        // then
        assert!(error.contains(path), "{error}");
        assert!(error.contains("Create it first"), "{error}");
        assert_eq!(
            get_rom_directory(&mut env.connection).await,
            crate::util::get_canonicalized_path(&env.rom_directory)
                .await
                .unwrap()
        );
    }
}
