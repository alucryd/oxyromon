use super::*;

const TO_ORIGINAL: [&str; 4] = ["convert-roms", "-f", "ORIGINAL", "-a"];

/// Checks that the ZIP of the merged set is still there, as it was, with the
/// games `left` in it, and that every ROM of `roms` is kept.
async fn assert_zip_kept(
    env: &mut TestEnv,
    zip_path: &Path,
    entries: &[(&str, &[u8])],
    left: &[&str],
    roms: &[(&str, &str, &[u8])],
) {
    let names: Vec<String> = zip_manifest(zip_path)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(
        names,
        entries.iter().map(|(name, _)| *name).collect::<Vec<_>>()
    );
    let stored_path = env.stored_path(zip_path);
    let mut games: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT games.name FROM games JOIN roms ON roms.game_id = games.id JOIN romfiles ON romfiles.id = roms.romfile_id WHERE romfiles.path = ?",
    )
    .bind(stored_path)
    .fetch_all(&mut *env.connection)
    .await
    .unwrap();
    games.sort();
    assert_eq!(games, left);
    assert_roms_kept(env, roms).await;
}

#[tokio::test]
async fn test_one_game_at_a_time() {
    for (first, left) in [
        ("parent", ["clone_shared", "clone_sub"]),
        ("clone_sub", ["clone_shared", "parent"]),
        ("clone_shared", ["clone_sub", "parent"]),
    ] {
        // given
        let (mut env, directory) = merged_set(&MERGED_ZIP).await;
        let zip_path = directory.join("parent.zip");

        // when
        let args = [&TO_ORIGINAL[..], &["-g", first]].concat();
        env.run(&args).await.unwrap();

        // then
        assert_zip_kept(&mut env, &zip_path, &MERGED_ZIP, &left, &MERGED_SET_ROMS).await;
        assert!(directory.join(first).is_dir());

        // when
        for game in left {
            assert!(zip_path.is_file());
            let args = [&TO_ORIGINAL[..], &["-g", game]].concat();
            env.run(&args).await.unwrap();
        }

        // then
        assert!(!zip_path.exists());
        assert_roms_kept(&mut env, &MERGED_SET_ROMS).await;
        for (game, name, _) in &MERGED_SET_ROMS[1..] {
            assert!(directory.join(game).join(name).is_file(), "{game}: {name}");
        }
    }
}

/// A game that fails its check after others were converted, or before.
#[tokio::test]
async fn test_failed_check() {
    for (index, failing) in [(1, "parent"), (2, "clone_sub"), (4, "clone_shared")] {
        // given
        let (mut env, directory) = merged_set(&MERGED_ZIP).await;
        let zip_path = directory.join("parent.zip");
        let mut entries = MERGED_ZIP;
        let damaged = vec![b'x'; entries[index].1.len()];
        entries[index].1 = &damaged;
        write_zstd_zip(&zip_path, &entries);

        // when
        env.run(&TO_ORIGINAL).await.unwrap();

        // then
        let name = entries[index].0.rsplit('/').next().unwrap();
        let roms: Vec<(&str, &str, &[u8])> = MERGED_SET_ROMS
            .into_iter()
            .filter(|(game, rom, _)| (*game, *rom) != (failing, name))
            .collect();
        assert_zip_kept(&mut env, &zip_path, &entries, &[failing], &roms).await;
    }
}

/// `-a` leaves out a game that misses a ROM: those it has stay in the ZIP.
#[tokio::test]
async fn test_incomplete_game() {
    // given
    let entries = &MERGED_ZIP[..4];
    let (mut env, directory) = merged_set(entries).await;
    let zip_path = directory.join("parent.zip");

    // when
    env.run(&TO_ORIGINAL).await.unwrap();

    // then
    let roms = &MERGED_SET_ROMS[..6];
    assert_zip_kept(&mut env, &zip_path, entries, &["clone_shared"], roms).await;
}

/// Neither of two files of the ROM's name and size is the ROM: the game is
/// skipped, and the run goes on.
#[tokio::test]
async fn test_rom_not_told_apart() {
    // given
    let data = [b"rom a", b"rom b", b"other"];
    let games: [GameRoms; 2] = [
        ("Game A", &[("x.rom", data[0])]),
        ("Game B", &[("x.rom", data[1])]),
    ];
    let entries: [(&str, &[u8]); 2] = [("x.rom", data[0]), ("Game B/x.rom", data[2])];
    let (mut env, directory) = one_archive(&games, &entries).await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&TO_ORIGINAL).await.unwrap();

    // then
    let output = term.contents();
    assert!(output.contains("CRC mismatch for \"x.rom\""), "{output}");
    let zip_path = directory.join("Games.zip");
    let roms: [(&str, &str, &[u8]); 1] = [("Game A", "x.rom", data[0])];
    assert_zip_kept(&mut env, &zip_path, &entries, &["Game B"], &roms).await;
}
