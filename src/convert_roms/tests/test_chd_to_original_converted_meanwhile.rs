use super::*;

/// Another run converts the game while the CHD is extracted: that run's file stays.
async fn assert_file_kept(extension: &str) {
    // given
    let (mut env, path) = chd_of_one_file(extension).await;
    let chd_path = env.stored_path(&path.with_extension(CHD_EXTENSION));
    let new_path = env.stored_path(&path);
    let mut other = other_connection(&mut env).await;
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
    let term = commit_at_check(&mut env, other, move || {
        std::fs::write(extracted_path, b"other run's").unwrap();
    });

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
    assert_eq!(std::fs::read(&path).unwrap(), b"other run's");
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
