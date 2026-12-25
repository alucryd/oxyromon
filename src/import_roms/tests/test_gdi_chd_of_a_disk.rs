use super::*;
use crate::test_support::{DatGame, TestEnv, chd_sha1, logiqx_dat};

const TRACKS: [&str; 3] = ["track01.iso", "track02.raw", "track03.iso"];

const SEED: u8 = 46;

/// The CHD of the GDI set made from `SEED`, imported as the disk of a software list's game, and a
/// DAT that lists `games`, if any. Returns the environment, the disk's path and a copy's.
async fn import_as_disk(games: &[DatGame<'_>]) -> (TestEnv, PathBuf, PathBuf) {
    let mut env = TestEnv::new().await;
    let dump = gdi_only_chd(&env, &gdi_only_set(SEED), "dump").await;
    let sha1 = chd_sha1(&dump).await;
    let copy = env.tmp_directory.join("copy.chd");
    std::fs::copy(&dump, &copy).unwrap();
    env.import_game_disk_dat(
        "Dreamcast (Software List)",
        &[("agame", None, &[("cdrom", &sha1)])],
    )
    .await;
    env.import_roms(&[&dump]).await;
    let romfile = env.single_romfile().await;
    let disk_path = env.romfile_path(&romfile);
    if !games.is_empty() {
        let dat_path = env.tmp_directory.join("Sega - Dreamcast.dat");
        std::fs::write(&dat_path, logiqx_dat("Sega - Dreamcast", games)).unwrap();
        env.run(&["import-dats", dat_path.to_str().unwrap()])
            .await
            .unwrap();
    }
    (env, disk_path, copy)
}

#[tokio::test]
async fn test_copy() {
    // given
    let (mut env, disk_path, copy) =
        import_as_disk(&[("Game A", &as_roms(&gdi_only_set(SEED)))]).await;

    // when
    import_with_output(&mut env, &["-u", "skip", "-t"], &copy).await;

    // then the set's game takes it, and the disk keeps its own
    assert!(!copy.exists());
    assert_eq!(romfiles_on_disk(&mut env).await, 2);
    assert_eq!(rom_names_at(&mut env, &disk_path).await, ["cdrom"]);
    let chd_path = env.rom_directory.join("Sega - Dreamcast/Game A.chd");
    assert_eq!(rom_names_at(&mut env, &chd_path).await, TRACKS);
}

#[tokio::test]
async fn test_copy_no_game_lists() {
    // given
    let (mut env, disk_path, copy) = import_as_disk(&[]).await;

    // when
    let output = import_with_output(&mut env, &["-u", "skip", "-d"], &copy).await;

    // then it is the disk's duplicate
    assert!(output.contains("Already imported"), "{output}");
    assert!(!output.contains("No match"), "{output}");
    assert!(!copy.exists());
    assert_eq!(rom_names_at(&mut env, &disk_path).await, ["cdrom"]);
}

#[tokio::test]
async fn test_its_file_imported_again() {
    // given
    let (mut env, disk_path, _) =
        import_as_disk(&[("Game A", &as_roms(&gdi_only_set(SEED)))]).await;
    let rows = env.rows().await;

    for flag in ["-t", "-d"] {
        // when
        import_with_output(&mut env, &["-u", "skip", "-f", flag], &disk_path).await;

        // then the set's game does not take it
        assert!(disk_path.is_file());
        assert_eq!(env.rows().await, rows);
    }
}

#[tokio::test]
async fn test_copy_of_game_without_sheet() {
    for (flag, romfiles) in [("-t", 2), ("-d", 1)] {
        // given
        let set = gdi_only_set(SEED);
        let (mut env, disk_path, copy) = import_as_disk(&[("Game A", &as_roms(&set)[1..])]).await;

        // when
        let output = import_with_output(&mut env, &["-u", "skip", flag], &copy).await;

        // then it is the disk's duplicate, though the library lacks the game's ROMs
        assert!(output.contains("Already imported"), "{output}");
        assert!(!output.contains("No match"), "{output}");
        assert!(!copy.exists());
        assert_eq!(romfiles_on_disk(&mut env).await, romfiles);
        assert_eq!(rom_names_at(&mut env, &disk_path).await, ["cdrom"]);
    }
}

#[tokio::test]
async fn test_copy_with_skipped_track() {
    // given two games that list one of its tracks, as only a CUE/BIN extraction gives it
    let staged = TestEnv::new().await;
    let dump = gdi_only_chd(&staged, &gdi_only_set(SEED), "dump").await;
    let track = cue_bin_tracks(&staged, &dump).await.remove(1);
    let roms = [("Track 2.bin", track.as_slice())];
    let (mut env, _, copy) = import_as_disk(&[("Game A", &roms), ("Game B", &roms)]).await;

    for flag in ["-t", "-d"] {
        // when
        let output = import_with_output(&mut env, &["-u", "skip", flag], &copy).await;

        // then
        assert!(output.contains("Multiple matches, skipping"), "{output}");
        assert!(copy.is_file(), "{output}");
    }
}
