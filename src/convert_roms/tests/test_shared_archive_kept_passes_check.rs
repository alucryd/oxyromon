use super::*;

/// The archive kept for `Game B`, outside arcade, passes `check-roms` with the file
/// of `Game A`, extracted from it, but not with one of no game.
#[tokio::test]
async fn test() {
    let games: [GameRoms; 2] = [
        ("Game A", &[("a.iso", b"rom a")]),
        ("Game B", &[("b.iso", b"rom b")]),
    ];
    let entries: [(&str, &[u8]); 3] = [
        ("a.iso", b"rom a"),
        ("b.iso", b"rom b"),
        ("c.iso", b"rom c"),
    ];
    for (entries, is_kept) in [(&entries[..2], true), (&entries[..], false)] {
        // given
        let (mut env, directory) = one_archive(&games, entries).await;
        env.run(&["convert-roms", "-f", "ORIGINAL", "-a", "-g", "Game A"])
            .await
            .unwrap();
        assert!(directory.join("Game A").join("a.iso").is_file());

        // when
        env.run(&["check-roms", "-a"]).await.unwrap();

        // then
        assert_eq!(directory.join("Games.zip").is_file(), is_kept);
        let trashed = directory.join("Trash").join("Games.zip");
        assert_eq!(trashed.is_file(), !is_kept);
        assert_roms_kept(&mut env, &[("Game A", "a.iso", b"rom a")]).await;
        if is_kept {
            assert_roms_kept(&mut env, &[("Game B", "b.iso", b"rom b")]).await;
        } else {
            // "Game B" is missing, until its ROM is imported again
            let system = env.system().await;
            assert_eq!(env.roms_with_romfiles(&system).await.len(), 1);
            env.run(&["import-roms", "--force", trashed.to_str().unwrap()])
                .await
                .unwrap();
            assert_eq!(env.roms_with_romfiles(&system).await.len(), 2);
        }
    }
}
