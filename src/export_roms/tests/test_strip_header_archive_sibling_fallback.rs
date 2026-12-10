use super::strip_header_support::*;
use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    let env = TestEnv::new().await;
    let stage_dir = env.tmp_directory.join("stage");
    let dest_dir = env.tmp_directory.join("dest");
    std::fs::create_dir_all(&stage_dir).unwrap();
    std::fs::create_dir_all(&dest_dir).unwrap();

    let staged = stage_dir.join("game.zip");
    let destination = dest_dir.join("game.zip");
    std::fs::write(&staged, b"new-archive-bytes").unwrap();
    std::fs::write(&destination, b"old-archive-bytes").unwrap();

    #[cfg(unix)]
    let victim = {
        let victim = env.tmp_directory.join("victim.bin");
        std::fs::write(&victim, b"untouched").unwrap();
        std::os::unix::fs::symlink(&victim, dest_dir.join("game.zip.part")).unwrap();
        victim
    };

    persist_staged_archive_via_sibling(&staged, &destination).unwrap();
    assert_eq!(std::fs::read(&destination).unwrap(), b"new-archive-bytes");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
        let probe = dest_dir.join("umask-probe");
        std::fs::File::create(&probe).unwrap();
        let expected_mode = std::fs::metadata(&probe).unwrap().permissions().mode() & 0o777;
        let actual_mode = std::fs::metadata(&destination)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(actual_mode, expected_mode);
    }

    // Missing staged archive fails without altering destination or leaving .part files
    let missing = stage_dir.join("missing.zip");
    let err = persist_staged_archive_via_sibling(&missing, &destination).unwrap_err();
    assert!(!err.to_string().is_empty());
    assert_eq!(std::fs::read(&destination).unwrap(), b"new-archive-bytes");

    #[cfg(unix)]
    std::fs::remove_file(dest_dir.join("game.zip.part")).unwrap();
    assert!(!has_part_files(&dest_dir));
}
