use super::*;

#[tokio::test]
async fn test() {
    // given
    let set = gdi_only_set(50);
    let mut env = library_with_files(&[("Game A", &as_roms(&set))], &[]).await;
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "CHD", system.id).await;
    let path = env.tmp_directory.join("dump.zip");
    crate::test_support::write_zip(&path, &as_roms(&set), zip::CompressionMethod::Stored);

    // when
    import_with_output(&mut env, &["-u", "skip"], &path).await;

    // then
    let directory = env.system_directory(&system).await;
    assert_eq!(
        rom_names_at(&mut env, &directory.join("Game A.chd")).await,
        ["track01.iso", "track02.raw", "track03.iso"]
    );
    assert!(std::fs::read(directory.join("Game A/disc.gdi")).unwrap() == set[0].1);
    assert_eq!(romfiles_on_disk(&mut env).await, 2);
    assert!(!directory.join("Game A.zip").exists());
}
