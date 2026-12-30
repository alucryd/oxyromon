use super::*;

/// The clone misses a ROM, so its others stay in the ZIP when the set goes to
/// `ORIGINAL`: the parent's files are not added to the ZIP that has them already.
#[tokio::test]
async fn test() {
    // given
    let entries = &MERGED_ZIP[..4];
    let (mut env, directory) = merged_set(entries).await;
    let zip_path = directory.join("parent.zip");
    let bytes = std::fs::read(&zip_path).unwrap();
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    let roms = &MERGED_SET_ROMS[..6];
    let parent = snapshot(&directory.join("parent"));
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();

    // then
    let output = term.contents();
    assert!(output.contains("rebuild-roms -f -m MERGED"), "{output}");
    assert_eq!(output.matches("rebuild-roms").count(), 1, "{output}");
    assert_eq!(std::fs::read(&zip_path).unwrap(), bytes);
    assert_eq!(snapshot(&directory.join("parent")), parent);
    assert_roms_kept(&mut env, roms).await;
    // the other games are converted
    for game in ["bios", "clone_sub"] {
        assert!(directory.join(format!("{game}.zip")).is_file(), "{game}");
        assert!(!directory.join(game).exists(), "{game}");
    }

    // when
    env.run(&["rebuild-roms", "-a", "-y", "-f", "-m", "MERGED"])
        .await
        .unwrap();

    // then
    assert_eq!(
        dir_entry_names(&directory),
        HashSet::from(["bios.zip".to_string(), "parent.zip".to_string()])
    );
    assert_roms_kept(&mut env, roms).await;
    let files = snapshot(&directory);
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    assert_eq!(snapshot(&directory), files);
}

/// A library of a parent's loose files and of a clone, in the ZIP of the parent's name,
/// and its directory.
async fn loose_parent() -> (TestEnv, PathBuf) {
    let (mut env, directory) = merged_set(&[
        ("clone_sub/prog.rom", CLONE_SUB_PROG_ROM),
        ("clone_only.rom", CLONE_ONLY_ROM),
    ])
    .await;
    let parent = env.tmp_directory.join("parent");
    std::fs::create_dir(&parent).unwrap();
    std::fs::write(parent.join("shared.rom"), SHARED_ROM).unwrap();
    std::fs::write(parent.join("prog.rom"), PARENT_PROG_ROM).unwrap();
    env.import_roms(&[&parent]).await;
    assert!(directory.join("parent").join("prog.rom").is_file());
    (env, directory)
}

/// The ZIP of the parent's name has other files than the parent's: they are
/// added to it.
#[tokio::test]
async fn test_other_files_in_the_zip() {
    // given
    let (mut env, directory) = loose_parent().await;

    // when
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();

    // then
    assert!(!directory.join("parent").exists());
    assert_eq!(zip_manifest(&directory.join("parent.zip")).len(), 4);
    assert_roms_kept(&mut env, &MERGED_SET_ROMS[..5]).await;
}

/// The parent fails its check: both its files are taken out of the ZIP again, and the
/// clone's stay.
#[tokio::test]
async fn test_damaged_file() {
    // given
    let (mut env, directory) = loose_parent().await;
    let zip_path = directory.join("parent.zip");
    let entries = zip_manifest(&zip_path);
    let damaged_path = directory.join("parent").join("prog.rom");
    env.corrupt(&damaged_path).await;
    let parent = snapshot(&directory.join("parent"));

    // when
    let output = convert_all(&mut env, &["ZIP"]).await;

    // then
    assert!(output.contains("Integrity check failed"), "{output}");
    assert_eq!(zip_manifest(&zip_path), entries);
    assert_eq!(snapshot(&directory.join("parent")), parent);
    assert_roms_kept(&mut env, &MERGED_SET_ROMS[3..5]).await;

    // when the file is replaced by a good copy
    std::fs::write(&damaged_path, PARENT_PROG_ROM).unwrap();
    convert_all(&mut env, &["ZIP"]).await;

    // then
    assert!(!directory.join("parent").exists());
    assert_eq!(zip_manifest(&zip_path).len(), 4);
    assert_roms_kept(&mut env, &MERGED_SET_ROMS[..5]).await;
}

/// Recompressing the clone left in the ZIP takes the parent's files out of it:
/// the parent is then added to it, in the same run.
#[tokio::test]
async fn test_recompress() {
    // given
    let (mut env, directory) = merged_set(&MERGED_ZIP).await;
    for game in ["parent", "clone_shared"] {
        env.run(&["convert-roms", "-f", "ORIGINAL", "-a", "-g", game])
            .await
            .unwrap();
    }

    // when
    env.run(&["convert-roms", "-f", "ZIP", "-a", "-r"])
        .await
        .unwrap();

    // then
    for game in ["parent", "clone_shared"] {
        assert!(!directory.join(game).exists(), "{game}");
    }
    assert_eq!(zip_manifest(&directory.join("parent.zip")).len(), 4);
    assert_roms_kept(&mut env, &MERGED_SET_ROMS).await;
}

/// A ZIP that can't be read, as an interrupted conversion leaves, stops the run
/// at its game: those before it are converted.
#[tokio::test]
async fn test_unreadable_zip() {
    // given
    let entries = [("shared.rom", SHARED_ROM), ("unique.rom", CLONE_ONLY_ROM)];
    let (mut env, directory) = parent_and_clone(&entries[1..], &entries).await;
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();
    std::fs::write(directory.join("zclone.zip"), b"PK\x03\x04").unwrap();

    // when
    let result = env.run(&["convert-roms", "-f", "ZIP", "-a"]).await;

    // then
    assert!(result.is_err());
    assert!(directory.join("parent.zip").is_file());
    assert!(!directory.join("parent").exists());
    let roms = [
        ("parent", "shared.rom", SHARED_ROM),
        ("zclone", "unique.rom", CLONE_ONLY_ROM),
    ];
    assert_roms_kept(&mut env, &roms).await;
}
