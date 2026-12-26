use super::*;

const TRACKS: [&str; 3] = ["track01.iso", "track02.raw", "track03.iso"];

/// Two GDI sets with the same sheet and the same track 2.
fn sets() -> [[(&'static str, Vec<u8>); 4]; 2] {
    let first = gdi_only_set(40);
    let mut second = gdi_only_set(41);
    second[2] = first[2].clone();
    [first, second]
}

#[tokio::test]
async fn test_two_games() {
    // given
    let [first, second] = sets();
    let mut env = library_with_files(
        &[("Game A", &as_roms(&first)), ("Game B", &as_roms(&second))],
        &[],
    )
    .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    for (set, name) in [(&first, "Game A"), (&second, "Game B")] {
        let dump = gdi_only_chd(&env, set, &format!("dump of {name}")).await;
        let sha1 = crate::test_support::chd_sha1(&dump).await;

        // when
        import_with_output(&mut env, &["-u", "skip", "-d"], &dump).await;

        // then each game has its own CHD
        assert!(!dump.exists());
        let chd_path = system_directory.join(format!("{name}.chd"));
        assert_eq!(crate::test_support::chd_sha1(&chd_path).await, sha1);
        assert_eq!(rom_names_at(&mut env, &chd_path).await, TRACKS);
    }
    assert_eq!(romfiles_on_disk(&mut env).await, 2);
}

#[tokio::test]
async fn test_track_already_loose() {
    // given a library with a loose track 2
    let set = gdi_only_set(42);
    let roms = as_roms(&set);
    let mut env = library_with_files(&[("Game A", &roms)], &roms[2..3]).await;
    let rows = env.rows().await;
    let dump = gdi_only_chd(&env, &set, "dump").await;

    for flag in ["-t", "-d"] {
        // when
        let output = import_with_output(&mut env, &["-u", "skip", flag], &dump).await;

        // then the CHD, which has the only copy of the others, stays
        assert!(output.contains("not imported yet"), "{output}");
        assert!(dump.is_file());
        assert_eq!(env.rows().await, rows);
    }
}

#[tokio::test]
async fn test_place_taken() {
    // given a file the database does not know at the CHD's place
    let set = gdi_only_set(43);
    let mut env = library_with_files(&[("Game A", &as_roms(&set))], &[]).await;
    let system = env.system().await;
    let chd_path = env.system_directory(&system).await.join("Game A.chd");
    std::fs::create_dir_all(chd_path.parent().unwrap()).unwrap();
    std::fs::write(&chd_path, b"other").unwrap();
    let dump = gdi_only_chd(&env, &set, "dump").await;

    for flag in ["-t", "-d"] {
        // when
        let output = import_with_output(&mut env, &["-u", "skip", flag], &dump).await;

        // then neither is lost
        assert!(output.contains("is already there"), "{output}");
        assert!(dump.is_file());
        assert_eq!(std::fs::read(&chd_path).unwrap(), b"other");
        assert_eq!(romfiles_on_disk(&mut env).await, 0);
    }
}
