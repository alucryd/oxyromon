use super::*;
use crate::test_support::dir_entry_names;

/// The disk is exported in an archive of its own, and the other game after it.
async fn assert_exported(destination: &Path) {
    let entries = parse_archive_entries(&destination.join("game.zip"))
        .await
        .unwrap();
    let entries: Vec<&str> = entries.iter().map(|(name, ..)| name.as_str()).collect();
    assert_eq!(entries, ["hdd.rdsk"]);
    assert!(!destination.join("game.zip").is_symlink());
    assert_archive_holds(
        &destination.join("other.zip"),
        &[("3.rom", b"the other game's ROM")],
    )
    .await;
    assert_eq!(
        dir_entry_names(destination),
        HashSet::from(["game.zip".to_owned(), "other.zip".to_owned()])
    );
}

#[tokio::test]
async fn test_hard_link_to_the_library() {
    // given
    let (mut env, zip_path) = with_rom_archive_and_disk().await;
    let library_zip = std::fs::read(&zip_path).unwrap();
    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir(&destination).unwrap();
    std::fs::hard_link(&zip_path, destination.join("game.zip")).unwrap();

    // when
    export_over(&mut env, "ZIP", &destination).await.unwrap();

    // then
    assert_eq!(std::fs::read(&zip_path).unwrap(), library_zip);
    assert_exported(&destination).await;
}

/// The link is replaced, and what it leads to is not changed.
#[cfg(unix)]
async fn assert_symlink_replaced(is_to_the_library: bool) {
    // given
    let (mut env, zip_path) = with_rom_archive_and_disk().await;
    let target = if is_to_the_library {
        zip_path
    } else {
        let other_path = env.tmp_directory.join("other.zip");
        std::fs::copy(&zip_path, &other_path).unwrap();
        other_path
    };
    let content = std::fs::read(&target).unwrap();
    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir(&destination).unwrap();
    std::os::unix::fs::symlink(&target, destination.join("game.zip")).unwrap();

    // when
    export_over(&mut env, "ZIP", &destination).await.unwrap();

    // then
    assert_eq!(std::fs::read(&target).unwrap(), content);
    assert_exported(&destination).await;
}

#[cfg(unix)]
#[tokio::test]
async fn test_symlink_to_the_library() {
    assert_symlink_replaced(true).await;
}

#[cfg(unix)]
#[tokio::test]
async fn test_symlink_to_another_file() {
    assert_symlink_replaced(false).await;
}

#[cfg(unix)]
#[tokio::test]
async fn test_symlink_to_the_library_with_strip_header() {
    use super::strip_header_support::*;

    // given
    let mut env = crate::test_support::TestEnv::with_dat(NES_HEADERED_DAT).await;
    let system = import_headered_nes_rom(&mut env).await;
    let romfile = env.single_romfile().await;
    let library_path = env.romfile_path(&romfile);
    let library_rom = std::fs::read(&library_path).unwrap();
    let destination = env.tmp_directory.join("destination");
    std::fs::create_dir(&destination).unwrap();
    let place = destination.join(EXPORTED_ZIP);
    std::os::unix::fs::symlink(&library_path, &place).unwrap();

    // when
    env.run(&[
        "export-roms",
        "-s",
        &system.name,
        "-f",
        "ZIP",
        "--strip-header",
        "-d",
        destination.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then
    assert_eq!(std::fs::read(&library_path).unwrap(), library_rom);
    assert!(!place.is_symlink());
    let stripped = std::fs::read(env.fixture_source(UNHEADERED_FIXTURE)).unwrap();
    assert_eq!(
        read_zip_entries(&place),
        vec![(EXPORTED_NES_ROM.to_owned(), stripped)]
    );
}
