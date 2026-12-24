use super::*;
use std::time::Duration;

/// Another run converts the game while the CHD is extracted: the file is that
/// run's by then, and stays.
async fn assert_file_kept(extension: &str) {
    // given
    let (mut env, path) = chd_of_one_file(extension).await;
    let chd_path = env.stored_path(&path.with_extension(CHD_EXTENSION));
    let new_path = env.stored_path(&path);
    let mut other = other_connection(&mut env).await;
    // holding the write lock until the extracted file is there commits the other
    // run's row before this run can store its own
    sqlx::query("BEGIN IMMEDIATE")
        .execute(&mut other)
        .await
        .unwrap();
    sqlx::query("UPDATE romfiles SET path = ? WHERE path = ?")
        .bind(&new_path)
        .bind(chd_path)
        .execute(&mut other)
        .await
        .unwrap();
    let extracted_path = path.clone();
    tokio::spawn(async move {
        while !extracted_path.exists() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        sqlx::query("COMMIT").execute(&mut other).await.unwrap();
    });
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains("File converted or moved meanwhile, skipping"),
        "{output}"
    );
    assert!(path.is_file());
    let romfiles = env.romfiles().await;
    assert!(romfiles.iter().any(|romfile| romfile.path == new_path));
}

#[tokio::test]
async fn test_single_track() {
    assert_file_kept(BIN_EXTENSION).await;
}

#[tokio::test]
async fn test_iso() {
    assert_file_kept(ISO_EXTENSION).await;
}
