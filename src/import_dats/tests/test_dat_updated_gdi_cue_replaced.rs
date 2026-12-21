use super::*;

/// A CUE/BIN game of one track, `track_name`, its sheet named as the GDI set's.
fn cue_game(track_name: &'static str, seed: u8) -> GameFiles {
    let cue =
        format!("FILE \"{track_name}\" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n");
    vec![
        ("disc.cue", cue.into_bytes()),
        (track_name, synthetic_bytes(500, seed, 1)),
    ]
}

#[tokio::test]
async fn test() {
    // given an update that gives the name of a GDI set with a cue sheet to a CUE/BIN game, whose
    // track it renames, while a file the database does not know has the set's cue sheet's place
    let mut set = gdi_set(1);
    set.push(("disc.cue", b"the set's".to_vec()));
    let (mut env, system_directory) =
        library(&[("Game", &set), ("Other", &cue_game("old.bin", 2))], &[]).await;
    let taken_path = system_directory.join("Game (GDI)").join("disc.cue");
    std::fs::create_dir(taken_path.parent().unwrap()).unwrap();
    std::fs::write(&taken_path, "another").unwrap();
    let renamed = cue_game("new.bin", 2);
    let dat_path = write_dat(
        &env,
        "20260202",
        &[
            ("Game", &renamed),
            ("Other", &cue_game("other.bin", 3)),
            ("Game (GDI)", &set),
        ],
    );

    // when
    update_dat(&mut env, &dat_path).await;

    // then trying the set's cue sheet again leaves the renamed one, which replaced it, alone
    let files = files_on_disk(&system_directory);
    let rows = files_in_database(&mut env).await;
    for (path, sha1) in files_in("Game", &renamed) {
        assert_eq!(files.get(&path), Some(&sha1), "{path}");
        assert_eq!(rows.get(&path), Some(&sha1), "{path}");
    }
    assert_eq!(completions(&mut env).await["Game"], Completion::Full as i64);
}
