use super::*;

/// Imports with `flags` the CHD of a GDI set whose tracks a game lists without a sheet:
/// check-roms would extract them as CUE/BIN, to other tracks. Checks that it is not imported,
/// and stays.
async fn assert_kept(flags: &[&str]) {
    // given
    let set = gdi_only_set(39);
    let mut env = library_with_files(&[("Game A", &as_roms(&set)[1..])], &[]).await;
    let dump = gdi_only_chd(&env, &set, "dump").await;

    // when
    let output = import_with_output(&mut env, flags, &dump).await;

    // then
    assert!(output.contains("not imported yet"), "{output}");
    assert!(dump.is_file());
    assert_eq!(romfiles_on_disk(&mut env).await, 0);
}

#[tokio::test]
async fn test() {
    assert_kept(&["-u", "skip"]).await;
}

#[tokio::test]
async fn test_trash() {
    assert_kept(&["-u", "skip", "-t"]).await;
}

#[tokio::test]
async fn test_delete() {
    assert_kept(&["-u", "skip", "-d"]).await;
}
