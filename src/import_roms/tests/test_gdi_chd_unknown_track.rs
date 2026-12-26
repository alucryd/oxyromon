use super::*;

/// Imports with `flags` the CHD of a GDI set whose track 3 no DAT lists. The library has the
/// ROMs `imported` of its game loose. Returns the environment, the CHD's path and what was
/// printed.
async fn import(
    imported: &[&str],
    flags: &[&str],
) -> (crate::test_support::TestEnv, PathBuf, String) {
    let set = gdi_only_set(33);
    let mut listed = set.clone();
    listed[3].1 = gdi_only_set(34)[3].1.clone();
    let roms = as_roms(&listed);
    let imported: Vec<(&str, &[u8])> = roms
        .iter()
        .copied()
        .filter(|(name, _)| imported.contains(name))
        .collect();
    let mut env = library_with_files(&[("Game A", &roms)], &imported).await;
    let dump = gdi_only_chd(&env, &set, "dump").await;
    let output = import_with_output(&mut env, flags, &dump).await;
    (env, dump, output)
}

/// Checks that the CHD stays, with the only copy of the tracks the library lacks.
async fn assert_kept(imported: &[&str]) {
    for mode in ["skip", "first"] {
        for flag in ["-t", "-d"] {
            // when
            let (mut env, dump, output) = import(imported, &["-u", mode, flag]).await;

            // then
            assert!(dump.is_file(), "{output}");
            assert!(output.contains("not imported yet"), "{output}");
            assert_eq!(romfiles_on_disk(&mut env).await, imported.len());
        }
    }
}

#[tokio::test]
async fn test_others_missing() {
    assert_kept(&[]).await;
}

#[tokio::test]
async fn test_one_other_missing() {
    assert_kept(&["track02.raw"]).await;
}

#[tokio::test]
async fn test_others_imported_trash() {
    // when
    let (mut env, dump, output) =
        import(&["track01.iso", "track02.raw"], &["-u", "skip", "-t"]).await;

    // then nothing that the library lacks was in the CHD, which matches no game
    assert!(output.contains("CRC mismatch"), "{output}");
    assert!(!dump.exists());
    assert_eq!(romfiles_on_disk(&mut env).await, 3);
}

#[tokio::test]
async fn test_others_imported_delete() {
    // when
    let (mut env, dump, output) =
        import(&["track01.iso", "track02.raw"], &["-u", "skip", "-d"]).await;

    // then
    assert!(output.contains("CRC mismatch"), "{output}");
    assert!(!dump.exists());
    assert_eq!(romfiles_on_disk(&mut env).await, 2);
}

#[tokio::test]
async fn test_cue_bin_game() {
    for flag in ["-t", "-d"] {
        // given a game that lists one of the CHD's tracks, as only a CUE/BIN extraction gives it
        let staged = crate::test_support::TestEnv::new().await;
        let dump = gdi_only_chd(&staged, &gdi_only_set(33), "dump").await;
        let track = cue_bin_tracks(&staged, &dump).await.remove(1);
        let other = gdi_only_set(34);
        let roms = [
            ("Game A (Track 1).bin", other[1].1.as_slice()),
            ("Game A (Track 2).bin", track.as_slice()),
        ];
        let mut env = library_with_files(&[("Game A", &roms)], &[]).await;

        // when
        let output = import_with_output(&mut env, &["-u", "skip", flag], &dump).await;

        // then
        assert!(dump.is_file(), "{output}");
        assert_eq!(romfiles_on_disk(&mut env).await, 0);
    }
}

#[tokio::test]
async fn test_cue_bin_track_of_two_games() {
    for flag in ["-t", "-d"] {
        // given two games that list one of the CHD's tracks, as only a CUE/BIN extraction gives it
        let staged = crate::test_support::TestEnv::new().await;
        let dump = gdi_only_chd(&staged, &gdi_only_set(33), "dump").await;
        let track = cue_bin_tracks(&staged, &dump).await.remove(1);
        let roms = [("Track 2.bin", track.as_slice())];
        let mut env = library_with_files(&[("Game A", &roms), ("Game B", &roms)], &[]).await;

        // when
        let output = import_with_output(&mut env, &["-u", "skip", flag], &dump).await;

        // then
        assert!(output.contains("Multiple matches, skipping"), "{output}");
        assert!(dump.is_file(), "{output}");
    }
}
