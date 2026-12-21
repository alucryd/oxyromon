use super::*;
use crate::test_support::{RecordingTerm, SyntheticGdiSpec, TestEnv, snapshot};
use std::time::SystemTime;

/// Imports a GDI game with an IP.BIN as a ZIP and converts it to each of
/// `formats`, its ROM `rom_name` given wrong hashes before the last, and
/// checks that last conversion was reverted.
async fn assert_reverted(formats: &[&str], rom_name: &str) {
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: "Rollback Game (USA)",
            companion_name: Some("IP.BIN"),
            seed: 71,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    env.import_roms(&[set.games[0].zip_path.as_path()]).await;
    let (last_format, formats) = formats.split_last().unwrap();
    for format in formats {
        env.run(&["convert-roms", "-f", format, "-a"])
            .await
            .unwrap();
    }

    let system = env.system().await;
    let system_dir = env.system_directory(&system).await;
    let roms = env.roms_with_romfiles(&system).await;
    let rom = roms.iter().find(|r| r.name == rom_name).unwrap();
    sqlx::query(
        "UPDATE roms SET crc = '00000000', md5 = '00000000000000000000000000000000', sha1 = '0000000000000000000000000000000000000000' WHERE id = ?",
    )
    .bind(rom.id)
    .execute(&mut *env.connection)
    .await
    .unwrap();

    let files = || {
        let mut entries = snapshot(&system_dir);
        // tracks written to a folder and removed again leave it modified
        for (path, _, modified) in &mut entries {
            if path.is_dir() {
                *modified = SystemTime::UNIX_EPOCH;
            }
        }
        entries
    };
    let files_before = files();
    let rows = |romfiles: Vec<Romfile>| -> Vec<(i64, String)> {
        romfiles
            .into_iter()
            .map(|romfile| (romfile.id, romfile.path))
            .collect()
    };
    let rows_before = rows(env.romfiles().await);
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    // when
    env.run(&["convert-roms", "-f", last_format, "-a"])
        .await
        .unwrap();

    // then the check failed, and the game is as it was
    let output = term.contents();
    assert!(
        output.contains("Integrity check failed, reverting conversion"),
        "{output}"
    );
    assert_eq!(files(), files_before);
    assert_eq!(rows(env.romfiles().await), rows_before);
}

#[tokio::test]
async fn test_zip_to_chd_track() {
    assert_reverted(&["CHD"], "track01.bin").await;
}

#[tokio::test]
async fn test_zip_to_chd_companion() {
    assert_reverted(&["CHD"], "IP.BIN").await;
}

#[tokio::test]
async fn test_loose_to_chd() {
    assert_reverted(&["ORIGINAL", "CHD"], "track01.bin").await;
}

#[tokio::test]
async fn test_chd_to_zip() {
    assert_reverted(&["CHD", "ZIP"], "track01.bin").await;
}

#[tokio::test]
async fn test_chd_to_original() {
    assert_reverted(&["CHD", "ORIGINAL"], "track01.bin").await;
}
