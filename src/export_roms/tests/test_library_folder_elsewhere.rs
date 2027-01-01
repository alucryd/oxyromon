use super::library_folder_support::*;

/// A folder above the `ROM_DIRECTORY`, as on a disk that holds the library and the
/// exports, and one below it that the library doesn't use.
#[tokio::test]
async fn test_around_the_library() {
    // given
    let (mut env, _) = with_two_systems().await;
    let unused = env.rom_directory.join("exports");
    std::fs::create_dir(&unused).unwrap();
    let above = env.rom_directory.parent().unwrap().to_path_buf();

    for directory in [above, unused] {
        // when
        export_into(&mut env, "ORIGINAL", &directory).await.unwrap();

        // then
        assert_eq!(std::fs::read(directory.join("Game.iso")).unwrap(), ROM_A);
    }
}

/// A folder above the one that a system's folder, a symlink, leads to.
#[cfg(unix)]
#[tokio::test]
async fn test_above_a_symlinked_folder() {
    // given
    let (mut env, library_path) = with_two_systems().await;
    let directory = env.tmp_directory.join("disk");
    std::fs::create_dir(&directory).unwrap();
    let system_directory = library_path.parent().unwrap();
    std::fs::rename(system_directory, directory.join("System B")).unwrap();
    std::os::unix::fs::symlink(directory.join("System B"), system_directory).unwrap();

    // when
    export_into(&mut env, "ORIGINAL", &directory).await.unwrap();

    // then
    assert_eq!(std::fs::read(directory.join("Game.iso")).unwrap(), ROM_A);
}

/// The library's other files are on a disk that is not mounted.
#[tokio::test]
async fn test_missing_files() {
    // given
    let (mut env, library_path) = with_two_systems().await;
    std::fs::remove_dir_all(library_path.parent().unwrap()).unwrap();
    let directory = env.tmp_directory.join("exports");
    std::fs::create_dir(&directory).unwrap();

    // when
    export_into(&mut env, "ORIGINAL", &directory).await.unwrap();

    // then
    assert_eq!(std::fs::read(directory.join("Game.iso")).unwrap(), ROM_A);
}
