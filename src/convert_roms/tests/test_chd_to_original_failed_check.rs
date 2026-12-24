use super::*;

/// Converts to `ORIGINAL` a CHD whose image is not the ROM its DAT lists: the
/// extracted file goes, the CHD and its row stay.
async fn assert_reverted(extension: &str) {
    // given
    let (mut env, _) = chd_of_one_file(extension).await;
    sqlx::query("UPDATE roms SET crc = '00000000', md5 = NULL, sha1 = NULL")
        .execute(&mut *env.connection)
        .await
        .unwrap();

    // when, then
    assert_not_converted(&mut env, "Integrity check failed, reverting conversion").await;
}

#[tokio::test]
async fn test_single_track() {
    assert_reverted(BIN_EXTENSION).await;
}

#[tokio::test]
async fn test_iso() {
    assert_reverted(ISO_EXTENSION).await;
}
