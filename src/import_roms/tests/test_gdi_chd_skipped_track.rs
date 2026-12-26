use super::*;

/// Imports, with each of `-t` and `-d`, the CHD of "Game A"'s GDI set, whose track `shared`
/// "Game B" lists too. "Game A" lists another track 2 when `other_track`, and no sheet unless
/// `has_sheet`. Checks that the CHD stays and that the track was skipped.
async fn assert_kept(shared: usize, other_track: bool, has_sheet: bool) {
    for flag in ["-t", "-d"] {
        // given
        let set = gdi_only_set(37);
        let mut listed = set.clone();
        if other_track {
            listed[2].1 = gdi_only_set(38)[2].1.clone();
        }
        let roms = as_roms(&listed);
        let games: [crate::test_support::DatGame<'_>; 2] = [
            ("Game A", if has_sheet { &roms } else { &roms[1..] }),
            ("Game B", &roms[shared..=shared]),
        ];
        let mut env = library_with_files(&games, &[]).await;
        let dump = gdi_only_chd(&env, &set, "dump").await;

        // when
        let output = import_with_output(&mut env, &["-u", "skip", flag], &dump).await;

        // then
        assert!(output.contains("Multiple matches, skipping"), "{output}");
        assert!(!output.contains("CRC mismatch"), "{output}");
        assert!(dump.is_file(), "{output}");
        assert_eq!(romfiles_on_disk(&mut env).await, 0);
    }
}

#[tokio::test]
async fn test_as_cue_bin_game_without_sheet() {
    // track 3 is the only one that a CUE/BIN extraction gives back too
    assert_kept(3, false, false).await;
}

#[tokio::test]
async fn test_as_cue_bin_other_track() {
    assert_kept(3, true, true).await;
}

#[tokio::test]
async fn test_as_gdi() {
    assert_kept(1, true, true).await;
}

#[tokio::test]
async fn test_as_cue_bin_then_matched() {
    // given
    let set = gdi_only_set(37);
    let roms = as_roms(&set);
    let mut env = library_with_files(&[("Game A", &roms), ("Game B", &roms[3..])], &[]).await;
    let dump = gdi_only_chd(&env, &set, "dump").await;

    // when
    let output = import_with_output(&mut env, &["-u", "skip", "-d"], &dump).await;

    // then the GDI tracks before it tell whose the skipped one is
    assert!(output.contains("Multiple matches, skipping"), "{output}");
    assert!(!dump.exists());
    let system = env.system().await;
    let chd_path = env.system_directory(&system).await.join("Game A.chd");
    assert_eq!(
        rom_names_at(&mut env, &chd_path).await,
        ["track01.iso", "track02.raw", "track03.iso"]
    );
}
