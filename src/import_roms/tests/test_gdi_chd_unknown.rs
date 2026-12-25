use super::*;

/// Imports with `flags` a GD-ROM's CHD that no DAT lists: checks whether it stays and how many
/// romfiles there are.
async fn assert_unknown(flags: &[&str], is_left: bool, romfiles: usize) {
    // given
    let mut env = library_with_files(&[("Game A", &as_roms(&gdi_only_set(35)))], &[]).await;
    let dump = gdi_only_chd(&env, &gdi_only_set(36), "dump").await;

    // when
    let output = import_with_output(&mut env, flags, &dump).await;

    // then
    assert_eq!(output.matches("CRC mismatch").count(), 1, "{output}");
    assert_eq!(dump.is_file(), is_left);
    assert_eq!(romfiles_on_disk(&mut env).await, romfiles);
}

#[tokio::test]
async fn test() {
    assert_unknown(&["-u", "skip"], true, 0).await;
}

#[tokio::test]
async fn test_trash() {
    assert_unknown(&["-u", "skip", "-t"], false, 1).await;
}

#[tokio::test]
async fn test_delete() {
    assert_unknown(&["-u", "skip", "-d"], false, 0).await;
}
