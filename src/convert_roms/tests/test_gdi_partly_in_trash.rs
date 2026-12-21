use super::*;
use crate::test_support::TestEnv;

const WARNING: &str = "in the trash";

#[tokio::test]
async fn test_trashed_sheet_to_original() {
    // given a game in a CHD, its sheet altered then trashed by check-roms
    let mut env = TestEnv::new().await;
    let system_directory = loose_gdi_games(&mut env).await;
    env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
    trash_bad_gdi_sheet(&mut env, &system_directory).await;

    // when, then its tracks are not extracted beside the sheet
    assert_bad_gdi_game_skipped(
        &mut env,
        &system_directory,
        &["convert-roms", "-f", "ORIGINAL", "-a"],
        WARNING,
    )
    .await;
    assert!(
        system_directory
            .join(GOOD_GDI_GAME)
            .join("track03.bin")
            .is_file()
    );
}

#[tokio::test]
async fn test_trashed_chd_to_archive() {
    for format in ["ZIP", "7Z"] {
        // given a game in an uncompressed CHD, whose altered track still
        // extracts, trashed by check-roms without its sheet and IP.BIN
        let mut env = TestEnv::new().await;
        let system_directory = loose_gdi_games(&mut env).await;
        let system = env.system().await;
        env.add_to_list("CHD_CD_COMPRESSION_ALGORITHMS", "none", system.id)
            .await;
        env.run(&["convert-roms", "-f", "CHD", "-a"]).await.unwrap();
        let chd_path = system_directory.join(format!("{BAD_GDI_GAME}.chd"));
        let mut bytes = std::fs::read(&chd_path).unwrap();
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0xFF;
        std::fs::write(&chd_path, bytes).unwrap();
        env.run(&["check-roms", "-a"]).await.unwrap();
        assert!(!chd_path.exists());

        // when, then the sheet and IP.BIN do not follow it there
        assert_bad_gdi_game_skipped(
            &mut env,
            &system_directory,
            &["convert-roms", "-f", format, "--no-check", "-a"],
            WARNING,
        )
        .await;
    }
}

#[tokio::test]
async fn test_loose_trashed_sheet_to_archive() {
    for format in ["ZIP", "7Z"] {
        // given a loose game, its sheet, the first of its files, trashed by check-roms
        let mut env = TestEnv::new().await;
        let system_directory = loose_gdi_games(&mut env).await;
        trash_bad_gdi_sheet(&mut env, &system_directory).await;

        // when, then its tracks are not archived in the trash
        assert_bad_gdi_game_skipped(
            &mut env,
            &system_directory,
            &["convert-roms", "-f", format, "--no-check", "-a"],
            WARNING,
        )
        .await;
    }
}

#[tokio::test]
async fn test_loose_trashed_sheet_to_chd() {
    // given a loose game, its sheet trashed by check-roms, where files of
    // another game have the names of its tracks
    let mut env = TestEnv::new().await;
    let system_directory = loose_gdi_games(&mut env).await;
    trash_bad_gdi_sheet(&mut env, &system_directory).await;
    for name in ["track01.bin", "track02.raw", "track03.bin"] {
        std::fs::copy(
            system_directory.join(GOOD_GDI_GAME).join(name),
            system_directory.join("Trash").join(name),
        )
        .unwrap();
    }

    // when, then no CHD is made of them for the game's own tracks to be deleted
    assert_bad_gdi_game_skipped(
        &mut env,
        &system_directory,
        &["convert-roms", "-f", "CHD", "--no-check", "-a"],
        "disc.gdi",
    )
    .await;
}
