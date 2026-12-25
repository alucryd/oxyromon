use super::*;
use crate::test_support::synthetic_bytes;

const CD: &[(&str, bool)] = &[
    ("Game A.cue", false),
    ("Game A.bin", true),
    ("Game A.sbi", false),
];
const DVD: &[(&str, bool)] = &[("Game A.iso", true), ("Game A.txt", false)];
const TWO_SHEETS: &[(&str, bool)] = &[
    ("Game A (1).cue", false),
    ("Game A (1).bin", true),
    ("Game A (2).bin", true),
    ("Game A (2).cue", false),
];

/// An archive or an ORE of the CHD would leave the other ROM out.
async fn assert_skipped(roms: &[(&str, bool)], format: &str) {
    let extra = roms.last().unwrap().0;
    assert_game_a_skipped(
        roms,
        format,
        &format!(
            "Other ROMs beside \"Sega - Dreamcast/Game A.chd\", such as \"{extra}\", skipping"
        ),
    )
    .await;
}

/// The CHD alone is converted to `format`, "Game A" being of `files` after it, and
/// the other ROM stays as it was.
async fn assert_converted(roms: &[(&str, bool)], format: &str, files: &[&str]) -> TestEnv {
    // given
    let mut env = TestEnv::with_games_in_chds(roms).await;
    let extra = roms.last().unwrap().0;
    let before = game_state(&mut env, "Game A").await;
    let extra_before = game_state(&mut env, extra).await;

    // when
    convert_game_b(&mut env, format, &[]).await;

    // then
    let after = game_state(&mut env, "Game A").await;
    let names: Vec<&str> = after
        .0
        .iter()
        .map(|(path, ..)| path.file_name().unwrap().to_str().unwrap())
        .collect();
    assert_eq!(names, files);
    assert_ne!(after.0, before.0);
    assert_eq!(after.1.len(), roms.len());
    assert_eq!(game_state(&mut env, extra).await, extra_before);
    env.run(&["check-roms", "-a"]).await.unwrap();
    assert_eq!(game_state(&mut env, "Game A").await, after);
    env
}

#[tokio::test]
async fn test_cd_to_chd() {
    assert_converted(CD, "CHD", &["Game A.chd", "Game A.cue", "Game A.sbi"]).await;
}

#[tokio::test]
async fn test_cd_to_ore() {
    assert_skipped(CD, "ORE").await;
}

#[tokio::test]
async fn test_cd_to_original() {
    assert_converted(CD, "ORIGINAL", &["Game A.bin", "Game A.cue", "Game A.sbi"]).await;
}

#[tokio::test]
async fn test_cd_to_sevenzip() {
    assert_skipped(CD, "7Z").await;
}

#[tokio::test]
async fn test_cd_to_zip() {
    assert_skipped(CD, "ZIP").await;
}

#[tokio::test]
async fn test_dvd_to_chd() {
    assert_converted(DVD, "CHD", &["Game A.chd", "Game A.txt"]).await;
}

#[tokio::test]
async fn test_dvd_to_ore() {
    assert_skipped(DVD, "ORE").await;
}

#[tokio::test]
async fn test_dvd_to_original() {
    assert_converted(DVD, "ORIGINAL", &["Game A.iso", "Game A.txt"]).await;
}

#[tokio::test]
async fn test_dvd_to_zip() {
    assert_skipped(DVD, "ZIP").await;
}

#[tokio::test]
async fn test_two_sheets_to_chd() {
    let files = ["Game A (1).cue", "Game A (2).cue", "Game A.chd"];
    assert_converted(TWO_SHEETS, "CHD", &files).await;
}

#[tokio::test]
async fn test_two_sheets_to_ore() {
    assert_skipped(TWO_SHEETS, "ORE").await;
}

#[tokio::test]
async fn test_two_sheets_to_original() {
    let mut files = TWO_SHEETS.iter().map(|(name, _)| *name).collect::<Vec<_>>();
    files.sort();

    let mut env = assert_converted(TWO_SHEETS, "ORIGINAL", &files).await;

    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let (_, rows) = game_state(&mut env, "Game A").await;
    for (name, _, path) in rows {
        assert_eq!(path, format!("{}/{name}", system.name));
        let data = std::fs::read(system_directory.join(&name)).unwrap();
        let index = TWO_SHEETS.iter().position(|rom| rom.0 == name).unwrap();
        if name.ends_with(".bin") {
            assert!(
                data == synthetic_bytes(data.len(), b'A', index as u8),
                "{name}"
            );
        } else {
            assert!(data.starts_with(format!("REM {name}\n").as_bytes()));
        }
    }
}

#[tokio::test]
async fn test_two_sheets_to_sevenzip() {
    assert_skipped(TWO_SHEETS, "7Z").await;
}

#[tokio::test]
async fn test_two_sheets_to_zip() {
    assert_skipped(TWO_SHEETS, "ZIP").await;
}

/// The other ROM is where the CHD would be extracted.
#[tokio::test]
async fn test_other_rom_in_the_way() {
    assert_game_a_skipped(
        &[
            ("Game A.cue", false),
            ("Game A (Track 1).bin", true),
            ("Game A.bin", false),
        ],
        "ORIGINAL",
        "Game A.bin\" already exists, skipping",
    )
    .await;
}

/// The other ROM is a track the CHD holds too: extracted, the CHD's third one
/// would take the second one's place.
#[tokio::test]
async fn test_track_beside_the_chd() {
    // given
    let tracks = ["Game A (1).bin", "Game A (2).bin", "Game A (3).bin"];
    let mut env = TestEnv::with_games_in_chds(&[
        ("Game A.cue", false),
        (tracks[0], true),
        (tracks[1], true),
        (tracks[2], true),
    ])
    .await;
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let loose_path = system_directory.join(tracks[1]);
    std::fs::write(&loose_path, b"track").unwrap();
    let romfile_id = CommonRomfile::from_path(&loose_path)
        .unwrap()
        .create(
            &mut env.connection,
            &env.progress_bar,
            RomfileType::Romfile,
            Some(system.id),
        )
        .await
        .unwrap();
    let roms = env.roms_with_romfiles(&system).await;
    let track = roms.iter().find(|rom| rom.name == tracks[1]).unwrap();
    update_rom_romfile(&mut env.connection, track.id, Some(romfile_id)).await;
    let before = game_state(&mut env, "Game A").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a", "--no-check"])
        .await
        .unwrap();

    // then
    let output = term.contents();
    assert!(
        output.contains("\"Sega - Dreamcast/Game A.chd\" holds 3 tracks for 2 ROMs, skipping"),
        "{output}"
    );
    assert_eq!(game_state(&mut env, "Game A").await, before);
    assert!(system_directory.join("Game B.bin").is_file());
}
