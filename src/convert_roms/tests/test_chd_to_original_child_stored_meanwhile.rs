use super::*;
use std::time::Duration;

/// Another connection gives the CHD a child while the CHD is extracted: the CHD,
/// which the child cannot be read without, is not converted.
async fn assert_parent_kept(extension: &str) {
    // given
    let (mut env, path) = chd_of_one_file(extension).await;
    let system = env.system().await;
    let child_id = create_romfile(
        &mut env.connection,
        "child.chd",
        1,
        RomfileType::Romfile,
        Some(system.id),
    )
    .await
    .unwrap();
    let chd_path = env.stored_path(&path.with_extension(CHD_EXTENSION));
    let mut other = other_connection(&mut env).await;
    // holding the write lock until the extracted file is there commits the child
    // after the first look for one and before the second
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut other)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE romfiles SET parent_id = (SELECT id FROM romfiles WHERE path = ?) WHERE id = ?",
    )
    .bind(chd_path)
    .bind(child_id)
    .execute(&mut other)
    .await
    .unwrap();
    tokio::spawn(async move {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        sqlx::query("COMMIT").execute(&mut other).await.unwrap();
    });

    // when, then
    assert_not_converted(&mut env, "CHD has children, skipping").await;
}

#[tokio::test]
async fn test_single_track() {
    assert_parent_kept(BIN_EXTENSION).await;
}

#[tokio::test]
async fn test_iso() {
    assert_parent_kept(ISO_EXTENSION).await;
}
