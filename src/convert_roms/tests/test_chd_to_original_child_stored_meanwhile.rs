use super::*;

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
    let system_directory = env.system_directory(&system).await;
    let files = snapshot(&system_directory);
    let rows = env.rows().await;
    let term = commit_at_check(&mut env, other, || {});

    // when
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then
    let output = term.contents();
    assert!(output.contains("CHD has children, skipping"), "{output}");
    assert_eq!(snapshot(&system_directory), files);
    assert_eq!(env.rows().await, rows);
}

#[tokio::test]
async fn test_single_track() {
    assert_parent_kept(BIN_EXTENSION).await;
}

#[tokio::test]
async fn test_iso() {
    assert_parent_kept(ISO_EXTENSION).await;
}
