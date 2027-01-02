use super::*;
use crate::test_support::{TestEnv, dir_entry_names};

/// The hashes of the tracks tell them apart without the sheet, which is exported as it
/// is but to `GDI` and `CHD`.
#[tokio::test]
async fn test_damaged() {
    // given
    let (mut env, set) = gdi_sets("CHD").await;
    let system = env.system().await;
    let directory = env.system_directory(&system).await;
    std::fs::write(directory.join("Game A/disc.gdi"), b"damaged").unwrap();

    for (format, names) in [
        ("7Z", vec!["Game A.7z", "Game B.7z"]),
        ("CHD", vec!["Game B.chd"]),
        ("GDI", vec!["Game B"]),
        ("ORIGINAL", vec!["Game A", "Game B"]),
        ("ZIP", vec!["Game A.zip", "Game B.zip"]),
    ] {
        // when
        let destination = new_destination(&env, format);
        let output = export_gdi_games(&mut env, &[format], &destination).await;

        // then
        assert_eq!(
            output.contains("Failed to export \"Game A\": Failed to check \""),
            names.len() == 1,
            "{output}"
        );
        let names = names.into_iter().map(str::to_owned).collect();
        assert_eq!(dir_entry_names(&destination), names);
    }
    let folder = env.tmp_directory.join("ORIGINAL/Game A");
    assert_eq!(std::fs::read(folder.join("disc.gdi")).unwrap(), b"damaged");
    std::fs::remove_file(folder.join("disc.gdi")).unwrap();
    assert_gdi_folder_without(&folder, &set.games[0], &["disc.gdi"]);
}

/// The sheet of "Game A" is the one its DAT lists, and lists no track.
#[tokio::test]
async fn test_without_tracks() {
    let roms = [
        ("Game A.gdi", false),
        ("Game A (1).bin", true),
        ("Game A (2).bin", true),
    ];
    for format in ["CHD", "GDI"] {
        let warning =
            "Game A.gdi\" does not list the tracks of \"Sega - Dreamcast/Game A.chd\", skipping";
        assert_game_a_not_exported(&roms, format, warning).await;
    }
    let mut env = TestEnv::with_games_in_chds(&roms).await;
    let (exported, _) = export_system(&mut env, "ORIGINAL").await;
    let expected = ["Game A", "Game B.bin", "Game B.cue"];
    assert_eq!(exported, expected.map(str::to_owned).into());
    assert_eq!(
        dir_entry_names(&env.tmp_directory.join("export-ORIGINAL/Game A")),
        roms.map(|(name, _)| name.to_owned()).into()
    );
}
