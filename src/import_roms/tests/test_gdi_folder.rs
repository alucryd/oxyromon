use super::*;
use crate::test_support::{TestEnv, dir_entry_names, synthetic_bytes};

/// The folders of two sets that share their sheet and other files, neither named
/// after its game, each go to their own game whole, and `sort-roms` has nothing to
/// move then.
#[tokio::test]
async fn test_shared_files() {
    for flags in [
        &["-u", "none"][..],
        &["-u", "skip"],
        &["-u", "first"],
        &["-u", "skip", "-t"],
        &["-u", "skip", "-d"],
        &["-u", "skip", "-f"],
        &["-u", "skip", "-a"],
        &["-u", "skip", "-s", "Test System"],
    ] {
        // given
        let sets = gdi_sets_sharing_files();
        let mut env = library_of_gdi_sets(&sets).await;
        let folders = ["dump 1", "dump 2"];
        for (set, name) in sets.iter().zip(folders) {
            write_set(&env, set, name);
        }
        let path = env.tmp_directory.join("sets");

        // when
        import_with_output(&mut env, flags, &path).await;

        // then
        for name in folders {
            assert!(dir_entry_names(&path.join(name)).is_empty(), "{flags:?}");
        }
        for (set, game) in sets.iter().zip(["Game A", "Game B"]) {
            assert_set_in_library(&mut env, game, set).await;
        }
        let rows = env.rows().await;
        env.run(&["sort-roms", "-a", "-y"]).await.unwrap();
        assert_eq!(env.rows().await, rows, "{flags:?}");
    }
}

/// The tracks tell the game whatever they are called, also beside an unknown file as
/// large as one of them.
#[tokio::test]
async fn test_renamed_files() {
    for mode in ["skip", "first"] {
        // given
        let sets = gdi_sets_sharing_files();
        let mut env = library_of_gdi_sets(&sets).await;
        let mut files = sets[1].clone();
        for (file, name) in files[1..].iter_mut().zip(["a.bin", "b.raw", "c.bin", "d"]) {
            file.0 = name;
        }
        files.push(("0.bin", synthetic_bytes(files[3].1.len(), 5, 0)));
        let path = write_set(&env, &files, "dump");

        // when
        let output = import_with_output(&mut env, &["-u", mode], &path).await;

        // then
        assert_set_in_library(&mut env, "Game B", &sets[1]).await;
        assert_eq!(env.romfiles().await.len(), 5, "{output}");
        assert_eq!(dir_entry_names(&path), ["0.bin".to_owned()].into());
    }
}

/// The set of the game that is second in the DAT is found by whichever hash the
/// DAT has, also when another system lists its audio track by another one.
#[tokio::test]
async fn test_other_hashes() {
    for missing in [&["crc"][..], &["crc", "md5"]] {
        // given
        let sets = gdi_sets_sharing_files();
        let mut env = TestEnv::new().await;
        let roms = sets.each_ref().map(|set| as_roms(set));
        let games = [("Game A", &*roms[0]), ("Game B", &*roms[1])];
        let mut dat = crate::test_support::logiqx_dat("Test System", &games);
        for hash in missing {
            let attribute = regex::Regex::new(&format!(" {hash}=\"[^\"]*\"")).unwrap();
            dat = attribute.replace_all(&dat, "").into_owned();
        }
        let dat_path = env.tmp_directory.join("Test System.dat");
        std::fs::write(&dat_path, dat).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
        env.import_games_dat("Z System", "1", &[("Track", &[roms[1][2]])])
            .await;
        let path = write_set(&env, &sets[1], "dump");

        // when
        import_with_output(&mut env, &["-u", "skip"], &path).await;

        // then
        assert!(dir_entry_names(&path).is_empty(), "without {missing:?}");
        assert_set_in_library(&mut env, "Game B", &sets[1]).await;
        assert_eq!(env.romfiles().await.len(), 5);
    }
}

/// The game imported is converted to the format its system prefers.
#[tokio::test]
async fn test_prefer_format() {
    for (format, archived, loose) in [("ZIP", 5, 0), ("7Z", 5, 0), ("CHD", 3, 2)] {
        // given
        let sets = gdi_sets_sharing_files();
        let mut env = library_of_gdi_sets(&sets).await;
        let system = env.system().await;
        env.set_string("PREFER_FORMAT", format, system.id).await;
        let path = write_set(&env, &sets[1], "dump");

        // when
        import_with_output(&mut env, &["-u", "skip"], &path).await;

        // then
        let file_name = format!("Game B.{}", format.to_lowercase());
        let converted = env.system_directory(&system).await.join(file_name);
        assert_eq!(rom_names_at(&mut env, &converted).await.len(), archived);
        assert_eq!(romfiles_on_disk(&mut env).await, 1 + loose);
        assert_eq!(env.roms_with_romfiles(&system).await.len(), 5);
    }
}

/// Tracks with the same bytes stay each under its own name, in a set put in its
/// folder in the library by hand.
#[tokio::test]
async fn test_identical_tracks() {
    // given
    let [mut set, other_set] = gdi_sets_sharing_files();
    let audio = set[2].1.clone();
    for name in ["track04.raw", "track05.raw", "track06.raw", "track07.raw"] {
        set.push((name, audio.clone()));
    }
    let sets = [set, other_set];
    let mut env = library_of_gdi_sets(&sets).await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let path = write_set(&env, &sets[0], "Game A");
    std::fs::create_dir_all(&system_directory).unwrap();
    std::fs::rename(&path, system_directory.join("Game A")).unwrap();

    // when
    import_with_output(&mut env, &["-u", "skip"], &system_directory).await;

    // then
    assert_set_in_library(&mut env, "Game A", &sets[0]).await;
    assert_eq!(env.romfiles().await.len(), 9);
}
