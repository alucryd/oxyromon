use super::*;

const A: &[u8] = &[1; 2048 * 20];
const B: &[u8] = &[2; 2048 * 20];

#[tokio::test]
async fn test_skipped() {
    let games: [GameRoms; 2] = [("Game A", &[("a.iso", A)]), ("Game B", &[("b.iso", B)])];
    let entries: [(&str, &[u8]); 2] = [("a.iso", A), ("b.iso", B)];
    for format in ["7Z", "CHD", "CSO", "ZSO"] {
        // given
        let (mut env, directory) = one_archive(&games, &entries).await;
        let files = snapshot(&directory);
        let rows = env.rows().await;
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();

        // then
        let output = term.contents();
        for game in ["Game A", "Game B"] {
            let message = format!(
                "Converting \"{game}\" to {format} would lose the other ROMs in \"Test System/Games.zip\""
            );
            assert!(output.contains(&message), "{output}");
        }
        assert_eq!(snapshot(&directory), files);
        assert_eq!(env.rows().await, rows);
    }
}

/// A game that lists an archive among its ROMs, which stays as it is, has the
/// archive of its ROMs kept as well.
#[tokio::test]
async fn test_one_game_that_lists_an_archive() {
    for (format, message) in [
        (
            "7Z",
            "Converting \"Game\" to 7Z would lose the other ROMs in",
        ),
        (
            "ORIGINAL",
            "still holds ROMs that were not converted, keeping it",
        ),
    ] {
        // given
        let roms: [(&str, &[u8]); 2] = [("a.iso", A), ("manual.zip", B)];
        let (mut env, directory) = one_archive(&[("Game", &roms)], &roms).await;
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();

        // then
        let output = term.contents();
        assert!(output.contains(message), "{output}");
        assert!(!output.contains("games"), "{output}");
        assert!(directory.join("Games.zip").is_file());
        assert_roms_kept(&mut env, &[("Game", "a.iso", A), ("Game", "manual.zip", B)]).await;
    }
}

/// Two games whose ROMs have one name, with the same bytes or not.
#[tokio::test]
async fn test_same_name_to_original() {
    let entries: [(&str, &[u8]); 2] = [("x.iso", A), ("Game B/x.iso", B)];
    for (b, entries) in [(A, &entries[..1]), (B, &entries[..])] {
        // given
        let games: [GameRoms; 2] = [("Game A", &[("x.iso", A)]), ("Game B", &[("x.iso", b)])];
        let (mut env, directory) = one_archive(&games, entries).await;

        // when
        env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
            .await
            .unwrap();

        // then
        assert_roms_kept(&mut env, &[("Game A", "x.iso", A), ("Game B", "x.iso", b)]).await;
        assert_eq!(env.romfiles().await.len(), 2);
        assert!(!directory.join("Games.zip").exists());
    }
}

/// The ROM a second game has too is in the new file: both games keep it.
#[tokio::test]
async fn test_same_rom_to_sevenzip() {
    // given
    let games: [GameRoms; 2] = [("Game A", &[("x.iso", A)]), ("Game B", &[("x.iso", A)])];
    let (mut env, directory) = one_archive(&games, &[("x.iso", A)]).await;

    // when
    env.run(&["convert-roms", "-f", "7Z", "-a", "-g", "Game A"])
        .await
        .unwrap();

    // then
    assert!(!directory.join("Games.zip").exists());
    let romfile = env.single_romfile().await;
    assert!(env.romfile_path(&romfile).is_file());
    let system = env.system().await;
    assert_eq!(env.roms_with_romfiles(&system).await.len(), 2);
}
