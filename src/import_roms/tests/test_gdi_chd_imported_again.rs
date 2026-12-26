use super::*;

/// Imports a second CHD of an imported GDI set with `flags`, and its own file again: checks that
/// both stay, and which ROMs the library has.
async fn assert_both_kept(flags: &[&str]) {
    // given
    let set = gdi_only_set(32);
    let mut env = library_with_files(&[("Game A", &as_roms(&set))], &[]).await;
    let dump = gdi_only_chd(&env, &set, "dump").await;
    let copy = env.tmp_directory.join("copy.chd");
    std::fs::copy(&dump, &copy).unwrap();
    import_with_output(&mut env, &["-u", "skip"], &dump).await;
    let system = env.system().await;
    let chd_path = env.system_directory(&system).await.join("Game A.chd");
    let rows = env.rows().await;

    for path in [&copy, &chd_path] {
        // when
        let output = import_with_output(&mut env, flags, path).await;

        // then
        assert!(output.contains("Already i"), "{output}");
        assert!(!output.contains("No match"), "{output}");
        assert!(copy.is_file() && chd_path.is_file());
        assert_eq!(env.rows().await, rows);
    }
}

#[tokio::test]
async fn test() {
    assert_both_kept(&["-u", "skip"]).await;
}

#[tokio::test]
async fn test_trash() {
    assert_both_kept(&["-u", "skip", "-f", "-t"]).await;
}

#[tokio::test]
async fn test_delete() {
    assert_both_kept(&["-u", "first", "-f", "-d"]).await;
}
