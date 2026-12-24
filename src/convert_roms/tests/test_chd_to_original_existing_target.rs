use super::*;

/// Converts to `ORIGINAL` a CHD in whose way a file is that the database does
/// not know, and checks both are left as they were.
async fn assert_not_extracted_over(extension: &str) {
    // given
    let (mut env, path) = chd_of_one_file(extension).await;
    std::fs::write(&path, b"stray").unwrap();

    // when, then
    let name = path.file_name().unwrap().to_str().unwrap();
    assert_not_converted(&mut env, &format!("{name}\" already exists, skipping")).await;
}

#[tokio::test]
async fn test_single_track() {
    assert_not_extracted_over(BIN_EXTENSION).await;
}

#[tokio::test]
async fn test_iso() {
    assert_not_extracted_over(ISO_EXTENSION).await;
}

#[tokio::test]
async fn test_rdsk() {
    assert_not_extracted_over(RDSK_EXTENSION).await;
}

#[tokio::test]
async fn test_riff() {
    assert_not_extracted_over(RIFF_EXTENSION).await;
}
