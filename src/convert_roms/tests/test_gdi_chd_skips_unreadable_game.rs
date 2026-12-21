use super::*;
use crate::test_support::{TestEnv, damage_header, damage_hunk};

/// Two GDI games in CHDs, the first's damaged by `damage`, given its bytes.
async fn damaged_gdi_chd(env: &mut TestEnv, damage: fn(Vec<u8>) -> Vec<u8>) -> PathBuf {
    let system_directory = loose_gdi_games(env).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    let chd_path = system_directory.join(format!("{BAD_GDI_GAME}.chd"));
    let bytes = std::fs::read(&chd_path).unwrap();
    std::fs::write(&chd_path, damage(bytes)).unwrap();
    system_directory
}

/// Converts both games with `args`, with and without the check, and checks the
/// first is skipped and `converted` written for the second.
async fn assert_skipped(args: &[&str], converted: &str) {
    for damage in [damage_hunk, damage_header] {
        for check in [&[][..], &["--no-check"]] {
            let mut env = TestEnv::new().await;
            let system_directory = damaged_gdi_chd(&mut env, damage).await;
            assert_bad_gdi_game_skipped(
                &mut env,
                &system_directory,
                &[args, check].concat(),
                &format!("{BAD_GDI_GAME}.chd"),
            )
            .await;
            assert!(system_directory.join(converted).is_file());
        }
    }
}

#[tokio::test]
async fn test_to_original() {
    assert_skipped(
        &["convert-roms", "-f", "ORIGINAL", "-a"],
        &format!("{GOOD_GDI_GAME}/track03.bin"),
    )
    .await;
}

#[tokio::test]
async fn test_to_zip() {
    assert_skipped(
        &["convert-roms", "-f", "ZIP", "-a"],
        &format!("{GOOD_GDI_GAME}.zip"),
    )
    .await;
}

#[tokio::test]
async fn test_to_sevenzip() {
    assert_skipped(
        &["convert-roms", "-f", "7Z", "-a"],
        &format!("{GOOD_GDI_GAME}.7z"),
    )
    .await;
}

#[tokio::test]
async fn test_recompress() {
    assert_skipped(
        &["convert-roms", "-f", "CHD", "-r", "-a"],
        &format!("{GOOD_GDI_GAME}.chd"),
    )
    .await;
}

/// Its `IP.BIN` gone, a game cannot be archived whole.
#[tokio::test]
async fn test_missing_companion_to_zip() {
    let mut env = TestEnv::new().await;
    let system_directory = loose_gdi_games(&mut env).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    std::fs::remove_file(system_directory.join(BAD_GDI_GAME).join("IP.BIN")).unwrap();

    assert_bad_gdi_game_skipped(
        &mut env,
        &system_directory,
        &["convert-roms", "-f", "ZIP", "-a"],
        "IP.BIN",
    )
    .await;

    assert!(
        system_directory
            .join(format!("{GOOD_GDI_GAME}.zip"))
            .is_file()
    );
}
