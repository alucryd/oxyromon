use super::*;

/// A foreign file goes before the foreign link to it, which is broken by then:
/// the link goes too, as no later run would find it.
#[tokio::test]
async fn test() {
    // given a file in the directory listed first, and a link to it in the other
    let mut env = TestEnv::new().await;
    for name in ["1", "2"] {
        std::fs::create_dir(env.rom_directory.join(name)).unwrap();
    }
    let directories: Vec<PathBuf> = WalkDir::new(&env.rom_directory)
        .min_depth(1)
        .into_iter()
        .map(|entry| entry.unwrap().into_path())
        .collect();
    let target = directories[0].join("target.rom");
    let link = directories[1].join("link.rom");
    std::fs::write(&target, b"1").unwrap();
    std::os::unix::fs::symlink(&target, &link).unwrap();

    // when
    purge_foreign_romfiles(
        &mut env.connection,
        &env.progress_bar,
        &mut Purge::new(true, None),
    )
    .await
    .unwrap();

    // then
    assert!(!target.exists());
    assert!(link.symlink_metadata().is_err());
    assert!(!directories[1].exists());
}
