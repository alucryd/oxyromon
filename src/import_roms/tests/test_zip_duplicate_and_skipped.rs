use super::*;
use crate::test_support::write_zip;

/// Imports with `flag` a ZIP holding a file the library has and one that two games lack, which is
/// skipped: checks that the ZIP stays.
async fn assert_zip_kept(flag: &str) {
    // given
    let shared: (&str, &[u8]) = ("shared.rom", b"shared");
    let a: (&str, &[u8]) = ("a.rom", b"a");
    let mut env = library_with_files(
        &[
            ("Game A", &[a, shared]),
            ("Game B", &[("b.rom", b"b"), shared]),
        ],
        &[a],
    )
    .await;
    let zip_path = env.tmp_directory.join("dump.zip");
    write_zip(&zip_path, &[a, shared], zip::CompressionMethod::Stored);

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
    assert!(zip_path.is_file());
    assert_eq!(romfiles_on_disk(&mut env).await.len(), 1);
}

#[tokio::test]
async fn test_trash() {
    assert_zip_kept("-t").await;
}

#[tokio::test]
async fn test_delete() {
    assert_zip_kept("-d").await;
}
