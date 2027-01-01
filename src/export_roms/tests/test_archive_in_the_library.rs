use super::*;
use crate::test_support::{TestEnv, dir_entry_names};

/// Exports to `folder`, that of the library's ZIP at `zip_path`, which the archive of the
/// disk would replace, and checks that it is refused.
async fn assert_refused(env: &mut TestEnv, folder: &Path, zip_path: &Path) {
    let library_zip = std::fs::read(zip_path).ok();
    let link = std::fs::read_link(zip_path).ok();
    let names = dir_entry_names(folder);

    // when
    let error = export_over(env, "ZIP", folder).await.unwrap_err();

    // then
    assert!(
        error
            .to_string()
            .contains("Refusing to overwrite managed library file"),
        "{error}"
    );
    assert_eq!(std::fs::read(zip_path).ok(), library_zip);
    assert_eq!(std::fs::read_link(zip_path).ok(), link);
    assert_eq!(dir_entry_names(folder), names);
}

#[tokio::test]
async fn test_file() {
    let (mut env, zip_path) = with_rom_archive_and_disk().await;
    assert_refused(&mut env, zip_path.parent().unwrap(), &zip_path).await;
}

/// The library's ZIP is a symlink, to another disk for example, which may be absent.
#[cfg(unix)]
#[tokio::test]
async fn test_symlink() {
    for (is_folder_symlink, is_broken) in
        [(false, false), (false, true), (true, false), (true, true)]
    {
        // given
        let (mut env, zip_path) = with_rom_archive_and_disk().await;
        let moved_path = env.tmp_directory.join("moved.zip");
        std::fs::rename(&zip_path, &moved_path).unwrap();
        std::os::unix::fs::symlink(&moved_path, &zip_path).unwrap();
        if is_broken {
            std::fs::remove_file(&moved_path).unwrap();
        }
        let folder = zip_path.parent().unwrap();
        if is_folder_symlink {
            let moved_folder = env.tmp_directory.join("moved");
            std::fs::rename(folder, &moved_folder).unwrap();
            std::os::unix::fs::symlink(&moved_folder, folder).unwrap();
        }

        assert_refused(&mut env, folder, &zip_path).await;
    }
}

/// The library's ZIP is a symlink that leads through one in the output directory, which
/// the archive of the disk would replace, or back to itself.
#[cfg(unix)]
#[tokio::test]
async fn test_symlink_through_the_output_directory() {
    use std::os::unix::fs::symlink;

    for is_loop in [false, true] {
        // given
        let (mut env, zip_path) = with_rom_archive_and_disk().await;
        let moved_path = env.tmp_directory.join("moved.zip");
        std::fs::rename(&zip_path, &moved_path).unwrap();
        let links = env.tmp_directory.join("links");
        let destination = env.tmp_directory.join("destination");
        std::fs::create_dir(&links).unwrap();
        std::fs::create_dir(&destination).unwrap();
        symlink(links.join("game.zip"), &zip_path).unwrap();
        // from its own folder
        symlink("../destination/game.zip", links.join("game.zip")).unwrap();
        let target = if is_loop { &zip_path } else { &moved_path };
        symlink(target, destination.join("game.zip")).unwrap();

        assert_refused(&mut env, &destination, &zip_path).await;
        assert_eq!(
            std::fs::read_link(destination.join("game.zip")).unwrap(),
            *target
        );
    }
}
