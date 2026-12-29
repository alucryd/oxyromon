use super::*;
use crate::test_support::TestEnv;

/// Without a DAT nothing can match: the import fails before it touches a file.
#[tokio::test]
async fn test() {
    // given
    let mut env = TestEnv::new().await;
    let path = env.tmp_directory.join("plain.rom");
    std::fs::write(&path, b"plain").unwrap();

    for flags in [&[][..], &["--trash"], &["--delete"]] {
        // when
        let mut arguments = vec!["import-roms", path.to_str().unwrap()];
        arguments.extend(flags);
        let error = env.run(&arguments).await.unwrap_err().to_string();

        // then
        assert!(error.contains("Import a DAT first"), "{error}");
        assert!(path.is_file(), "{flags:?}");
        assert!(find_romfiles(&mut env.connection).await.is_empty());
        assert_eq!(std::fs::read_dir(&env.rom_directory).unwrap().count(), 0);
    }
}
