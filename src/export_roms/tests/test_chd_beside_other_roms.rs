use super::*;
use crate::test_support::TestEnv;

const CD: &[(&str, bool)] = &[
    ("Game A.cue", false),
    ("Game A.bin", true),
    ("Game A.sbi", false),
];
const DVD: &[(&str, bool)] = &[("Game A.iso", true), ("Game A.txt", false)];
const TWO_SHEETS: &[(&str, bool)] = &[
    ("Game A (1).cue", false),
    ("Game A.bin", true),
    ("Game A (2).cue", false),
];

/// The export would leave the other ROM out.
async fn assert_skipped(roms: &[(&str, bool)], format: &str) {
    let extra = roms.last().unwrap().0;
    assert_game_a_not_exported(
        roms,
        format,
        &format!(
            "Other ROMs beside \"Sega - Dreamcast/Game A.chd\", such as \"{extra}\", skipping"
        ),
    )
    .await;
}

#[tokio::test]
async fn test_cd_to_chd() {
    // given
    let mut env = TestEnv::with_games_in_chds(CD).await;

    // when
    let (exported, _) = export_system(&mut env, "CHD").await;

    // then the CHD is copied, without the other ROM
    assert_eq!(
        exported,
        HashSet::from(["Game A.chd".to_owned(), "Game B.chd".to_owned()])
    );
}

#[tokio::test]
async fn test_cd_to_gdi() {
    assert_skipped(CD, "GDI").await;
}

#[tokio::test]
async fn test_cd_to_iso() {
    assert_skipped(CD, "ISO").await;
}

#[tokio::test]
async fn test_cd_to_original() {
    assert_skipped(CD, "ORIGINAL").await;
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
    // given
    let mut env = TestEnv::with_games_in_chds(DVD).await;

    // when
    let (exported, _) = export_system(&mut env, "CHD").await;

    // then the CHD is copied, without the other ROM
    assert_eq!(
        exported,
        HashSet::from(["Game A.chd".to_owned(), "Game B.chd".to_owned()])
    );
}

#[tokio::test]
async fn test_dvd_to_gdi() {
    assert_skipped(DVD, "GDI").await;
}

#[tokio::test]
async fn test_dvd_to_iso() {
    assert_skipped(DVD, "ISO").await;
}

#[tokio::test]
async fn test_dvd_to_original() {
    assert_skipped(DVD, "ORIGINAL").await;
}

#[tokio::test]
async fn test_dvd_to_sevenzip() {
    assert_skipped(DVD, "7Z").await;
}

#[tokio::test]
async fn test_dvd_to_zip() {
    assert_skipped(DVD, "ZIP").await;
}

#[tokio::test]
async fn test_two_sheets_to_chd() {
    // given
    let mut env = TestEnv::with_games_in_chds(TWO_SHEETS).await;

    // when
    let (exported, _) = export_system(&mut env, "CHD").await;

    // then the CHD is copied, without the other ROM
    assert_eq!(
        exported,
        HashSet::from(["Game A.chd".to_owned(), "Game B.chd".to_owned()])
    );
}

#[tokio::test]
async fn test_two_sheets_to_gdi() {
    assert_skipped(TWO_SHEETS, "GDI").await;
}

#[tokio::test]
async fn test_two_sheets_to_iso() {
    assert_skipped(TWO_SHEETS, "ISO").await;
}

#[tokio::test]
async fn test_two_sheets_to_original() {
    assert_skipped(TWO_SHEETS, "ORIGINAL").await;
}

#[tokio::test]
async fn test_two_sheets_to_sevenzip() {
    assert_skipped(TWO_SHEETS, "7Z").await;
}

#[tokio::test]
async fn test_two_sheets_to_zip() {
    assert_skipped(TWO_SHEETS, "ZIP").await;
}
