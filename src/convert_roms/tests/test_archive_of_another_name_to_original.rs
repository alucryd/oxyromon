use super::*;

/// A clone's ROMs alone in a ZIP of its parent's name go to the clone's folder,
/// where the other commands leave them.
#[tokio::test]
async fn test() {
    // given
    let roms = [
        ("clone_only.rom", CLONE_ONLY_ROM),
        ("prog.rom", CLONE_SUB_PROG_ROM),
    ];
    let (mut env, directory) = parent_and_clone(&roms, &roms).await;
    let archive = env.single_romfile().await;
    assert_eq!(archive.path, env.stored_path(&directory.join("parent.zip")));

    // when
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then
    assert_eq!(
        dir_entry_names(&directory),
        HashSet::from(["zclone".to_string()])
    );
    let expected = roms.map(|(name, data)| ("zclone", name, data));
    assert_roms_kept(&mut env, &expected).await;

    // when
    let kept = snapshot(&directory);
    let rows = env.rows().await;
    let path = directory.to_str().unwrap();
    for args in [
        &["sort-roms", "-a", "-y"][..],
        &["check-roms", "-a"],
        &["import-roms", "-s", "Test", path],
    ] {
        env.run(args).await.unwrap();

        // then
        assert_eq!(snapshot(&directory), kept, "{args:?}");
        assert_eq!(env.rows().await, rows, "{args:?}");
    }
}
