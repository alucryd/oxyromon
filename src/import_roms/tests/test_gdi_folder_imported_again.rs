use super::*;
use crate::test_support::dir_entry_names;

/// A game in the library gets the files it lacks from its folder. Those it has
/// stay there, rather than being deleted or going to the game that shares them.
#[tokio::test]
async fn test_missing_file() {
    for flags in [
        &["-u", "skip"][..],
        &["-u", "first"],
        &["-u", "skip", "-t"],
        &["-u", "skip", "-d"],
        &["-u", "skip", "-f"],
    ] {
        for missing in [None, Some("track03.iso"), Some("IP.BIN")] {
            // given
            let sets = gdi_sets_sharing_files();
            let mut env = library_of_gdi_sets(&sets).await;
            let mut files = sets[0].clone();
            files.retain(|(name, _)| Some(*name) != missing);
            let path = write_set(&env, &files, "first dump");
            import_with_output(&mut env, &["-u", "skip"], &path).await;
            let path = write_set(&env, &sets[0], "dump");

            // when
            let output = import_with_output(&mut env, flags, &path).await;

            // then
            assert_set_in_library(&mut env, "Game A", &sets[0]).await;
            assert_eq!(env.romfiles().await.len(), 5, "{output}");
            let names = files.iter().map(|(name, _)| (*name).to_owned()).collect();
            assert_eq!(dir_entry_names(&path), names, "{flags:?}: {output}");
        }
    }
}

/// A set's folder in the library, imported with a file put back and a copy of a
/// track beside it: the first joins its game, the other stays.
#[tokio::test]
async fn test_library_folder() {
    // given
    let sets = gdi_sets_sharing_files();
    let mut env = library_of_gdi_sets(&sets).await;
    let path = write_set(&env, &sets[0][..4], "dump");
    import_with_output(&mut env, &["-u", "skip"], &path).await;
    let system = env.system().await;
    let folder = env.system_directory(&system).await.join("Game A");
    let copy = folder.join("copy.raw");
    std::fs::write(folder.join("IP.BIN"), &sets[0][4].1).unwrap();
    std::fs::write(&copy, &sets[0][2].1).unwrap();
    let library = env.rom_directory.clone();

    // when
    import_with_output(&mut env, &["-d", "-u", "skip"], &library).await;

    // then
    std::fs::remove_file(&copy).unwrap();
    assert_set_in_library(&mut env, "Game A", &sets[0]).await;
    assert_eq!(env.romfiles().await.len(), 5);
}
