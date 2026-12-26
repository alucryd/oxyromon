use super::*;
use crate::test_support::{GameRoms, synthetic_bytes};

/// A CUE sheet of an audio track in each of the files of these names.
fn cue_sheet(names: &[&str]) -> Vec<u8> {
    let mut sheet = String::new();
    for (index, name) in names.iter().enumerate() {
        sheet.push_str(&format!(
            "FILE \"{name}\" BINARY\n  TRACK {:02} AUDIO\n    INDEX 01 00:00:00\n",
            index + 1
        ));
    }
    sheet.into_bytes()
}

/// Converts to `format` game A, of `files`, loose or in a ZIP, and game B, a
/// single disc after it. Game A must keep every file, as `lost_file` would not
/// be in the new one, and game B must convert.
async fn assert_game_a_kept(
    files: &[(&str, &[u8])],
    archived: bool,
    format: &str,
    lost_file: &str,
) {
    for flags in [&["--no-check"][..], &[]] {
        // given
        let mut env = TestEnv::new().await;
        let track = synthetic_bytes(64 * 2352, 9, 0);
        let sheet = cue_sheet(&["Game B.bin"]);
        let game_b: GameRoms<'_> = ("Game B", &[("Game B.cue", &sheet), ("Game B.bin", &track)]);
        env.import_games_dat("Test System", "20261225", &[("Game A", files), game_b])
            .await;
        let staged = env.sibling_directory("staged");
        std::fs::create_dir_all(&staged).unwrap();
        for (name, data) in files.iter().chain(game_b.1) {
            std::fs::write(staged.join(name), data).unwrap();
        }
        env.import_roms(&[&staged]).await;
        if archived {
            env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
        }
        let before = library_of_game_a(&mut env).await;
        assert_eq!(before.0.len(), if archived { 1 } else { files.len() });
        let (progress_bar, term) = RecordingTerm::progress_bar();
        env.progress_bar = progress_bar;

        // when
        let mut args = vec!["convert-roms", "-f", format, "-a"];
        args.extend(flags);
        env.run(&args).await.unwrap();

        // then
        let output = term.contents();
        assert_eq!(
            library_of_game_a(&mut env).await,
            before,
            "{args:?}: {output}"
        );
        let warning =
            format!("\"Game A\" would lose \"{lost_file}\" in a conversion to {format}, skipping");
        assert!(output.contains(&warning), "{args:?}: {output}");
        let converted = format!("Game B.{}", format.to_lowercase());
        assert!(
            env.romfiles()
                .await
                .iter()
                .any(|romfile| romfile.path.ends_with(&converted)),
            "{args:?}: {output}"
        );
    }
}

/// Game A's files as they are on disk, and the file of each of its ROMs.
async fn library_of_game_a(
    env: &mut TestEnv,
) -> (
    Vec<(PathBuf, u64, std::time::SystemTime)>,
    Vec<(String, String)>,
) {
    let mut files = snapshot(&env.rom_directory);
    files.retain(|(path, ..)| path.is_file() && !path.to_string_lossy().contains("Game B"));
    let system = env.system().await;
    let mut roms = vec![];
    for rom in env.roms_with_romfiles(&system).await {
        if !rom.name.starts_with("Game B") {
            let romfile = find_romfile_by_id(&mut env.connection, rom.romfile_id.unwrap()).await;
            roms.push((rom.name, romfile.path));
        }
    }
    (files, roms)
}

#[tokio::test]
async fn test_two_discs() {
    let (first, second) = (cue_sheet(&["Disc 1.bin"]), cue_sheet(&["Disc 2.bin"]));
    let tracks = [1, 2].map(|seed| synthetic_bytes(64 * 2352, seed, 0));
    let files: [(&str, &[u8]); 4] = [
        ("Disc 1.cue", &first),
        ("Disc 1.bin", &tracks[0]),
        ("Disc 2.cue", &second),
        ("Disc 2.bin", &tracks[1]),
    ];

    assert_game_a_kept(&files, false, "CHD", "Disc 2.bin").await;
    assert_game_a_kept(&files, true, "CHD", "Disc 1.cue").await;
}

#[tokio::test]
async fn test_unnamed_bin() {
    let sheet = cue_sheet(&["Track 1.bin"]);
    let tracks = [1, 2].map(|seed| synthetic_bytes(64 * 2352, seed, 0));
    let files: [(&str, &[u8]); 3] = [
        ("Game A.cue", &sheet),
        ("Track 1.bin", &tracks[0]),
        ("Track 2.bin", &tracks[1]),
    ];

    for format in ["CHD", "ORE"] {
        for archived in [false, true] {
            assert_game_a_kept(&files, archived, format, "Track 2.bin").await;
        }
    }
}

// the check compares the tracks alone, so it passed without the other sheet
#[tokio::test]
async fn test_two_sheets_of_one_disc() {
    let sheet = cue_sheet(&["Track 1.bin"]);
    let other_sheet = [b"REM OTHER\n".as_slice(), &sheet].concat();
    let track = synthetic_bytes(64 * 2352, 1, 0);
    let files: [(&str, &[u8]); 3] = [
        ("Disc.cue", &sheet),
        ("Disc (Other).cue", &other_sheet),
        ("Track 1.bin", &track),
    ];

    assert_game_a_kept(&files, true, "CHD", "Disc (Other).cue").await;
}
