use super::*;
use crate::test_support::TestEnv;
use std::os::unix::fs::PermissionsExt;

#[tokio::test]
async fn test() {
    // given
    let env = TestEnv::new().await;
    let source = env.tmp_directory.join("source.rom");
    let destination = env.tmp_directory.join("destination.rom");
    std::fs::write(&source, b"rom").unwrap();
    std::fs::write(&destination, b"old").unwrap();
    std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o640)).unwrap();

    // when
    replace_via_sibling(&source, &destination).unwrap();

    // then
    assert_eq!(std::fs::read(&destination).unwrap(), b"rom");
    let mode = std::fs::metadata(&destination)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o640);
}
