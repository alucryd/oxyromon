use super::*;
use crate::test_support::dir_entry_names;

/// What is in the folder besides the set is imported as it would be elsewhere: the
/// file of another game that shares the sheet, the folder of a set and a file nothing
/// matches. The folder's game is the one whose files have the DAT's names.
#[tokio::test]
async fn test_other_files() {
    // given
    let sets = gdi_sets_sharing_files();
    let other_set = gdi_only_set(3).to_vec();
    let roms = sets.each_ref().map(|set| as_roms(set));
    let games = [
        ("Game A", &*roms[0]),
        ("Game B", &*roms[1]),
        ("Game C", &*as_roms(&other_set)),
    ];
    let mut env = library_with_files(&games, &[]).await;
    let path = write_set(&env, &sets[0], "dump");
    write_set(&env, &other_set, "dump/inner");
    for (name, bytes) in [
        ("another.iso", &sets[1][3].1),
        ("readme.txt", &b"readme".to_vec()),
    ] {
        std::fs::write(path.join(name), bytes).unwrap();
    }

    // when
    import_with_output(&mut env, &["-t", "-u", "skip"], &path).await;

    // then
    assert_eq!(dir_entry_names(&path), ["inner".to_owned()].into());
    assert!(dir_entry_names(&path.join("inner")).is_empty());
    assert_set_in_library(&mut env, "Game A", &sets[0]).await;
    assert_set_in_library(&mut env, "Game B", &sets[1][3..4]).await;
    assert_set_in_library(&mut env, "Game C", &other_set).await;
    // with the readme, in the trash
    assert_eq!(env.romfiles().await.len(), 11);
}

/// A second copy of a track that two games list is left when nobody can be asked,
/// as nothing tells whether it is the other's. One that no game lacks goes, and one
/// of a track that the folder's game had before is the other's.
#[tokio::test]
async fn test_copy_of_track() {
    for (mode, copied, left, imported) in [
        ("skip", Some(2), 1, 5),
        ("skip", Some(1), 0, 5),
        ("skip", None, 0, 6),
        ("first", Some(2), 0, 6),
    ] {
        // given
        let sets = gdi_sets_sharing_files();
        let mut env = library_of_gdi_sets(&sets).await;
        let mut files = sets[0].clone();
        if let Some(index) = copied {
            files.push(("copy.bin", files[index].1.clone()));
        } else {
            let path = write_set(&env, &files[2..3], "track");
            import_with_output(&mut env, &["-u", "first"], &path).await;
        }
        let path = write_set(&env, &files, "dump");

        // when
        let output = import_with_output(&mut env, &["-d", "-u", mode], &path).await;

        // then
        assert_set_in_library(&mut env, "Game A", &sets[0]).await;
        assert_eq!(dir_entry_names(&path).len(), left, "{output}");
        assert_eq!(env.romfiles().await.len(), imported, "{output}");
    }
}

/// The files of a folder whose sheet matches no game, or that has two sheets, are
/// imported one by one: those that only one game lists are.
#[tokio::test]
async fn test_no_set() {
    for sheets in [&["disc.gdi"][..], &["disc.gdi", "copy.gdi"]] {
        // given
        let sets = gdi_sets_sharing_files();
        let mut env = library_of_gdi_sets(&sets).await;
        let path = write_set(&env, &sets[0], "dump");
        for sheet in sheets {
            let mut bytes = sets[0][0].1.clone();
            // written again with other line endings
            if sheets.len() == 1 {
                bytes.insert(1, b'\r');
            }
            std::fs::write(path.join(sheet), bytes).unwrap();
        }

        // when
        import_with_output(&mut env, &["-u", "skip"], &path).await;

        // then
        let tracks = [sets[0][1].clone(), sets[0][3].clone()];
        assert_set_in_library(&mut env, "Game A", &tracks).await;
        assert_eq!(env.romfiles().await.len(), 2);
        assert_eq!(dir_entry_names(&path).len(), 2 + sheets.len());
    }
}
