use super::*;
use crate::test_support::{TestEnv, synthetic_bytes};

/// Imports twice with `flag` a GDI set's ZIP while another file has a track's place: checks that
/// both stay, the ZIP holding the only copy of that track.
async fn assert_zip_kept(flag: &str) {
    // given
    let mut env = TestEnv::new().await;
    let other_file = synthetic_bytes(500, 5, 1);
    let (path, _, zip_path, _) =
        import_gdi_zip_onto(&mut env, &[flag], |_| other_file.clone()).await;
    let zip = std::fs::read(&zip_path).unwrap();

    // when
    env.run(&[
        "import-roms",
        "-u",
        "skip",
        flag,
        zip_path.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert!(std::fs::read(&zip_path).ok() == Some(zip));
    assert!(std::fs::read(&path).unwrap() == other_file);
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 4);
}

#[tokio::test]
async fn test_trash() {
    assert_zip_kept("-t").await;
}

#[tokio::test]
async fn test_delete() {
    assert_zip_kept("-d").await;
}
