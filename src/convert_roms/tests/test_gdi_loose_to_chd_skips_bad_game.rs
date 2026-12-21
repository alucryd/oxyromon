use super::*;
use crate::test_support::TestEnv;

/// Breaks the first of two loose GDI games with `break_game`, given its
/// folder, and checks that converting both to CHD skips it with `warning`.
async fn assert_skipped(break_game: impl FnOnce(&Path), warning: &str) {
    let mut env = TestEnv::new().await;
    let system_directory = loose_gdi_games(&mut env).await;
    break_game(&system_directory.join(BAD_GDI_GAME));

    // without the check, which would keep the loose files of a CHD gone wrong
    assert_bad_gdi_game_skipped(
        &mut env,
        &system_directory,
        &["convert-roms", "-f", "CHD", "--no-check", "-a"],
        warning,
    )
    .await;

    assert!(
        system_directory
            .join(format!("{GOOD_GDI_GAME}.chd"))
            .is_file()
    );
    assert_eq!(
        dir_entry_names(&system_directory.join(GOOD_GDI_GAME)),
        std::collections::HashSet::from(["disc.gdi".to_owned(), "IP.BIN".to_owned()])
    );
}

#[tokio::test]
async fn test_last_track_missing() {
    assert_skipped(
        |folder| std::fs::remove_file(folder.join("track03.bin")).unwrap(),
        "track03.bin",
    )
    .await;
}

#[tokio::test]
async fn test_middle_track_missing() {
    assert_skipped(
        |folder| std::fs::remove_file(folder.join("track02.raw")).unwrap(),
        "track02.raw",
    )
    .await;
}

#[tokio::test]
async fn test_unsupported_sector_size() {
    assert_skipped(
        |folder| {
            let sheet = folder.join("disc.gdi");
            let content = std::fs::read_to_string(&sheet).unwrap();
            std::fs::write(&sheet, content.replacen("4 2352", "4 2336", 1)).unwrap();
        },
        "2336",
    )
    .await;
}

#[tokio::test]
async fn test_sheet_naming_another_track() {
    assert_skipped(
        |folder| {
            let sheet = folder.join("disc.gdi");
            let content = std::fs::read_to_string(&sheet).unwrap();
            std::fs::write(&sheet, content.replace("track03.bin", "track09.bin")).unwrap();
        },
        "GDI track \"track09.bin\" not found",
    )
    .await;
}
